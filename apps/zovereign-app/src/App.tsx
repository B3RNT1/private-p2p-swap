import { useEffect, useMemo, useState } from "react";
import {
  cancelMaker,
  connectTaker,
  fetchLivePrices,
  getAppStatus,
  getMakerStatus,
  isTauriRuntime,
  listPairs,
  onMakerComplete,
  onSessionEvent,
  runLocalDemo,
  runP2pDemo,
  startMakerListen,
} from "./api";
import {
  defaultReceiveAmount,
  defaultSendAmount,
  formatAmount,
  formatRateChip,
  parseDisplayAmount,
  quoteFromRate,
  rateFromAmounts,
  toBaseUnits,
} from "./amounts";
import {
  clearOverride,
  effectiveRate,
  formatUpdatedAgo,
  formatUsd,
  loadOverrides,
  loadPriceCache,
  saveOverride,
  savePriceCache,
  type CachedCoinPrice,
} from "./rates";
import { QrTicket } from "./QrTicket";
import type {
  AppStatus,
  MakerStatus,
  PairInfo,
  SessionEvent,
  SwapPath,
  SwapReport,
} from "./types";

type Tab = "swap" | "p2p" | "more";
type P2pMode = "create" | "join";
type RunMode = "p2p" | "local";
type ResultSide = "got-zkas" | "got-base";

const FALLBACK_COINS = ["KAS", "BTC", "XMR", "ZEC", "ZMR", "USDT"] as const;

export default function App() {
  const native = isTauriRuntime();
  const [tab, setTab] = useState<Tab>("swap");
  const [p2pMode, setP2pMode] = useState<P2pMode>("create");
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [pairs, setPairs] = useState<PairInfo[]>([]);
  const [pair, setPair] = useState("kas-zkas");
  const [path, setPath] = useState<SwapPath>("happy");
  const [runMode, setRunMode] = useState<RunMode>("p2p");
  const [sendAmount, setSendAmount] = useState(defaultSendAmount());
  const [receiveAmount, setReceiveAmount] = useState(defaultReceiveAmount());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<SwapReport | null>(null);
  const [resultSide, setResultSide] = useState<ResultSide>("got-zkas");
  const [maker, setMaker] = useState<MakerStatus | null>(null);
  const [ticketInput, setTicketInput] = useState("");
  const [copied, setCopied] = useState(false);
  const [showTestNote, setShowTestNote] = useState(false);
  const [showDetails, setShowDetails] = useState(false);
  const [progress, setProgress] = useState<string | null>(null);
  const [overrides, setOverrides] = useState<Record<string, number>>(() => loadOverrides());
  const [priceCache, setPriceCache] = useState(() => {
    const cached = loadPriceCache();
    return cached ? { ...cached, live: false } : null;
  });
  const [priceBusy, setPriceBusy] = useState(false);
  const [priceError, setPriceError] = useState<string | null>(null);
  const [editingRate, setEditingRate] = useState(false);
  const [rateDraft, setRateDraft] = useState("");
  const [now, setNow] = useState(() => Date.now());

  const selected = useMemo(
    () => pairs.find((item) => item.id === pair) ?? pairs[0],
    [pairs, pair],
  );
  const sendAsset = selected?.base_asset ?? "KAS";
  const coins = pairs.length > 0 ? pairs.map((item) => item.base_asset) : [...FALLBACK_COINS];
  const lastReport = report ?? maker?.report ?? null;
  const waitingForPeer = Boolean(maker?.active && maker.ticket && !maker.report);
  const prices = priceCache?.prices ?? {};
  const rateInfo = effectiveRate(pair, sendAsset, overrides, prices);
  const currentRate = rateInfo.rate;
  const rateMode =
    rateInfo.mode === "live" && priceCache && !priceCache.live ? "cached" : rateInfo.mode;

  useEffect(() => {
    void (async () => {
      try {
        const [nextStatus, nextPairs] = await Promise.all([getAppStatus(), listPairs()]);
        setStatus(nextStatus);
        setPairs(nextPairs);
        if (nextPairs[0]) {
          const first = nextPairs[0];
          setPair(first.id);
          const cached = loadPriceCache();
          const nextRate = effectiveRate(
            first.id,
            first.base_asset,
            loadOverrides(),
            cached?.prices ?? {},
          );
          const quoted = quoteFromRate(defaultSendAmount(), nextRate.rate);
          if (quoted) setReceiveAmount(quoted);
        }
      } catch (err) {
        setError(friendlyError(err));
      }
    })();
  }, []);

  useEffect(() => {
    let unlistenEvents: (() => void) | undefined;
    let unlistenDone: (() => void) | undefined;
    void onSessionEvent((event) => {
      setProgress(progressFromEvent(event));
      if (event.ticket) {
        void getMakerStatus().then(setMaker);
      }
    }).then((fn) => {
      unlistenEvents = fn;
    });
    void onMakerComplete(() => {
      void getMakerStatus().then((next) => {
        setMaker(next);
        if (next.report) {
          setReport(next.report);
          setResultSide("got-base");
          setProgress(resultTitle(next.report));
        }
      });
    }).then((fn) => {
      unlistenDone = fn;
    });
    return () => {
      unlistenEvents?.();
      unlistenDone?.();
    };
  }, []);

  useEffect(() => {
    if (!maker?.active) return;
    const timer = window.setInterval(() => {
      void getMakerStatus().then((next) => {
        setMaker(next);
        if (next.report) {
          setReport(next.report);
          setResultSide("got-base");
          setProgress(resultTitle(next.report));
        }
      });
    }, 750);
    return () => window.clearInterval(timer);
  }, [maker?.active]);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    void refreshPrices(false);
    // Load cached prices immediately, then refresh from public feeds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (overrides[pair]) return;
    applyRate(pair, sendAmount);
    // Recompute You get when the selected pair or live prices change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pair, priceCache, sendAsset]);

  async function refreshPrices(manual: boolean) {
    setPriceBusy(true);
    if (manual) setPriceError(null);
    try {
      const live = await fetchLivePrices();
      const nextPrices: Record<string, CachedCoinPrice> = {};
      for (const item of live.prices) {
        if (item.live && typeof item.usd === "number" && item.usd > 0) {
          nextPrices[item.asset] = { usd: item.usd, source: item.source ?? "public feed" };
        }
      }
      const nextCache = {
        fetchedAt: live.fetched_at_unix * 1000,
        live: true,
        prices: nextPrices,
      };
      savePriceCache(nextCache);
      setPriceCache(nextCache);
      setPriceError(null);
      if (!overrides[pair]) {
        const nextRate = effectiveRate(pair, sendAsset, overrides, nextPrices);
        const quoted = quoteFromRate(sendAmount, nextRate.rate);
        if (quoted) setReceiveAmount(quoted);
      }
    } catch (err) {
      setPriceCache((current) => (current ? { ...current, live: false } : current));
      setPriceError(err instanceof Error ? err.message : String(err));
    } finally {
      setPriceBusy(false);
    }
  }

  function applyRate(
    nextPair: string,
    nextSend: string,
    nextOverrides = overrides,
    nextPrices = prices,
  ) {
    const asset = pairs.find((item) => item.id === nextPair)?.base_asset ?? sendAsset;
    const quoted = quoteFromRate(
      nextSend,
      effectiveRate(nextPair, asset, nextOverrides, nextPrices).rate,
    );
    if (quoted) setReceiveAmount(quoted);
  }

  function rememberRate(nextPair: string, send: string, receive: string) {
    const nextRate = rateFromAmounts(send, receive);
    if (nextRate === null) return;
    setOverrides(saveOverride(nextPair, nextRate));
  }

  function selectCoin(asset: string) {
    const next = pairs.find((item) => item.base_asset === asset);
    if (!next) return;
    setPair(next.id);
    setEditingRate(false);
    applyRate(next.id, sendAmount);
  }

  function onSendAmount(value: string) {
    setSendAmount(value);
    applyRate(pair, value);
  }

  function onReceiveAmount(value: string) {
    setReceiveAmount(value);
    rememberRate(pair, sendAmount, value);
  }

  function commitRateDraft() {
    const nextRate = Number(rateDraft);
    if (!Number.isFinite(nextRate) || nextRate <= 0) {
      setEditingRate(false);
      return;
    }
    const nextOverrides = saveOverride(pair, nextRate);
    setOverrides(nextOverrides);
    applyRate(pair, sendAmount, nextOverrides);
    setEditingRate(false);
  }

  function useLiveRate() {
    const nextOverrides = clearOverride(pair);
    setOverrides(nextOverrides);
    applyRate(pair, sendAmount, nextOverrides);
    setEditingRate(false);
  }

  function parsedAmounts(): { base: number; quote: number } | null {
    const base = toBaseUnits(sendAmount, sendAsset);
    const quote = toBaseUnits(receiveAmount, "ZKAS");
    if (base === null || quote === null) return null;
    return { base, quote };
  }

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(friendlyError(err));
      setProgress(null);
    } finally {
      setBusy(false);
    }
  }

  function resetSwap() {
    setReport(null);
    setError(null);
    setShowDetails(false);
    setProgress(null);
    setCopied(false);
  }

  async function copyTicket() {
    if (!maker?.ticket) return;
    await navigator.clipboard.writeText(maker.ticket);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  }

  async function swapNow() {
    const amounts = parsedAmounts();
    if (!amounts) {
      setError("Enter a valid amount greater than zero.");
      return;
    }
    await run(async () => {
      setReport(null);
      setShowDetails(false);
      setResultSide("got-zkas");
      setProgress(runMode === "local" ? "Swapping" : "Connecting");
      const next =
        runMode === "local"
          ? await runLocalDemo(pair, path)
          : await runP2pDemo(pair, path, amounts.base, amounts.quote);
      setReport(next);
      setProgress(resultTitle(next));
    });
  }

  async function createOffer() {
    const amounts = parsedAmounts();
    if (!amounts) {
      setError("Enter a valid amount greater than zero.");
      return;
    }
    await run(async () => {
      setReport(null);
      setShowDetails(false);
      setResultSide("got-base");
      setProgress("Waiting for other person…");
      setMaker(await startMakerListen(pair, path, amounts.base, amounts.quote));
    });
  }

  async function joinOffer() {
    const amounts = parsedAmounts();
    if (!amounts) {
      setError("Enter a valid amount greater than zero.");
      return;
    }
    if (ticketInput.trim().length === 0) {
      setError("Paste the offer code first.");
      return;
    }
    const ticketPair = pairFromTicket(ticketInput);
    if (ticketPair) setPair(ticketPair);
    await run(async () => {
      setReport(null);
      setShowDetails(false);
      setResultSide("got-zkas");
      setProgress("Connecting");
      const next = await connectTaker(ticketInput, path, amounts.base, amounts.quote);
      setReport(next);
      setProgress(resultTitle(next));
    });
  }

  const liveProgress =
    progress ?? (waitingForPeer ? "Waiting for other person…" : busy ? "Swapping" : null);

  return (
    <div className="shell">
      <header className="topbar">
        <div>
          <p className="brand">Zovereign</p>
          <h1>{tab === "p2p" ? "P2P" : tab === "more" ? "More" : "Swap"}</h1>
        </div>
        <button
          className="test-pill"
          type="button"
          onClick={() => setShowTestNote((open) => !open)}
          aria-expanded={showTestNote}
        >
          Test Mode (Simnet)
        </button>
      </header>

      {showTestNote && (
        <p className="test-note">
          Test prototype. Mainnet coins are refused.
        </p>
      )}

      {!native && <p className="preview-note">Preview only. Install the app to run a swap.</p>}

      {error && <p className="error banner">{friendlyBanner(error)}</p>}

      {tab === "swap" && (
        <section className="stack">
          <PriceBar
            cacheLive={Boolean(priceCache?.live)}
            fetchedAt={priceCache?.fetchedAt ?? null}
            now={now}
            busy={priceBusy}
            error={priceError}
            onRefresh={() => void refreshPrices(true)}
          />
          <article className="swap-card">
            <AmountBox
              label="You send"
              coins={coins}
              selected={sendAsset}
              onSelect={selectCoin}
              amount={sendAmount}
              onAmount={onSendAmount}
              usd={formatUsd(parseDisplayAmount(sendAmount) ?? 0, prices[sendAsset]?.usd)}
            />
            <RateChip
              baseAsset={sendAsset}
              rate={currentRate}
              mode={rateMode}
              canUseLive={rateMode === "manual" && Boolean(prices[sendAsset] && prices.ZKAS)}
              editing={editingRate}
              draft={rateDraft}
              onDraft={setRateDraft}
              onEdit={() => {
                setRateDraft(String(currentRate));
                setEditingRate(true);
              }}
              onCommit={commitRateDraft}
              onUseLive={useLiveRate}
            />
            <div className="swap-arrow" aria-hidden="true">
              ↓
            </div>
            <AmountBox
              label="You get"
              coins={["ZKAS"]}
              selected="ZKAS"
              amount={receiveAmount}
              onAmount={onReceiveAmount}
              usd={formatUsd(parseDisplayAmount(receiveAmount) ?? 0, prices.ZKAS?.usd)}
            />
            <button
              className="primary"
              type="button"
              disabled={busy || !native || Boolean(maker?.active)}
              onClick={() => void swapNow()}
            >
              {busy ? liveProgress ?? "Swapping" : "Swap Now"}
            </button>
          </article>

          {(busy || lastReport) && (
            <ResultCard
              progress={liveProgress}
              report={lastReport}
              side={resultSide}
              showDetails={showDetails}
              onToggleDetails={() => setShowDetails((open) => !open)}
              onNewSwap={resetSwap}
            />
          )}
        </section>
      )}

      {tab === "p2p" && (
        <section className="stack">
          <div className="segmented" role="tablist" aria-label="Two-device swap">
            <button
              type="button"
              className={p2pMode === "create" ? "active" : ""}
              onClick={() => setP2pMode("create")}
            >
              Create Offer
            </button>
            <button
              type="button"
              className={p2pMode === "join" ? "active" : ""}
              onClick={() => setP2pMode("join")}
            >
              Join Offer
            </button>
          </div>

          {p2pMode === "create" && (
            <article className="swap-card">
              <PriceBar
                cacheLive={Boolean(priceCache?.live)}
                fetchedAt={priceCache?.fetchedAt ?? null}
                now={now}
                busy={priceBusy}
                error={priceError}
                onRefresh={() => void refreshPrices(true)}
              />
              <AmountBox
                label="They send"
                coins={coins}
                selected={sendAsset}
                onSelect={selectCoin}
                amount={sendAmount}
                onAmount={onSendAmount}
                usd={formatUsd(parseDisplayAmount(sendAmount) ?? 0, prices[sendAsset]?.usd)}
              />
              <RateChip
                baseAsset={sendAsset}
                rate={currentRate}
                mode={rateMode}
                canUseLive={rateMode === "manual" && Boolean(prices[sendAsset] && prices.ZKAS)}
                editing={editingRate}
                draft={rateDraft}
                onDraft={setRateDraft}
                onEdit={() => {
                  setRateDraft(String(currentRate));
                  setEditingRate(true);
                }}
                onCommit={commitRateDraft}
                onUseLive={useLiveRate}
              />
              <div className="swap-arrow" aria-hidden="true">
                ↓
              </div>
              <AmountBox
                label="You send"
                coins={["ZKAS"]}
                selected="ZKAS"
                amount={receiveAmount}
                onAmount={onReceiveAmount}
                usd={formatUsd(parseDisplayAmount(receiveAmount) ?? 0, prices.ZKAS?.usd)}
              />
              <p className="hint">Both phones need the same Wi-Fi.</p>
              <div className="row-actions">
                <button
                  className="primary"
                  type="button"
                  disabled={busy || !native || Boolean(maker?.active)}
                  onClick={() => void createOffer()}
                >
                  Create Offer
                </button>
                {maker?.active && (
                  <button
                    className="ghost"
                    type="button"
                    onClick={() => run(async () => setMaker(await cancelMaker()))}
                  >
                    Cancel
                  </button>
                )}
              </div>
              {maker?.ticket && (
                <div className="ticket-box">
                  <QrTicket value={maker.ticket} />
                  <button className="primary" type="button" onClick={() => void copyTicket()}>
                    {copied ? "Copied" : "Copy Code"}
                  </button>
                  <p className="status-line">
                    {maker.report
                      ? resultTitle(maker.report)
                      : maker.active
                        ? "Waiting for other person…"
                        : "Offer closed"}
                  </p>
                </div>
              )}
              {maker?.error && <p className="error">{friendlyBanner(maker.error)}</p>}
            </article>
          )}

          {p2pMode === "join" && (
            <article className="swap-card">
              <label className="field">
                Paste offer code
                <textarea
                  value={ticketInput}
                  onChange={(event) => setTicketInput(event.target.value)}
                  placeholder="Paste offer code"
                  rows={4}
                  autoCapitalize="off"
                  autoCorrect="off"
                  spellCheck={false}
                />
              </label>
              <p className="hint">Both phones need the same Wi-Fi.</p>
              <button
                className="primary"
                type="button"
                disabled={busy || !native || ticketInput.trim().length === 0}
                onClick={() => void joinOffer()}
              >
                {busy ? liveProgress ?? "Swapping" : "Join & Swap"}
              </button>
            </article>
          )}

          {(busy || lastReport || waitingForPeer) && (
            <ResultCard
              progress={
                waitingForPeer && !lastReport ? "Waiting for other person…" : liveProgress
              }
              report={lastReport}
              side={resultSide}
              showDetails={showDetails}
              onToggleDetails={() => setShowDetails((open) => !open)}
              onNewSwap={() => {
                resetSwap();
                setTicketInput("");
              }}
            />
          )}
        </section>
      )}

      {tab === "more" && (
        <section className="stack">
          <article className="card">
            <h2>Testing</h2>
            <p className="hint">Everyday swaps can ignore this screen.</p>
            <div className="choice-list" role="radiogroup" aria-label="Swap mode">
              <label className={runMode === "p2p" ? "choice active" : "choice"}>
                <input
                  type="radio"
                  name="run-mode"
                  checked={runMode === "p2p"}
                  onChange={() => setRunMode("p2p")}
                />
                <span>
                  <strong>Two-device style swap</strong>
                  <small>Default. Swap Now runs a live peer session on this phone.</small>
                </span>
              </label>
              <label className={runMode === "local" ? "choice active" : "choice"}>
                <input
                  type="radio"
                  name="run-mode"
                  checked={runMode === "local"}
                  onChange={() => setRunMode("local")}
                />
                <span>
                  <strong>Local practice swap</strong>
                  <small>Runs the on-device simnet engine with built-in test amounts.</small>
                </span>
              </label>
            </div>
            <label className="toggle">
              <input
                type="checkbox"
                checked={path === "abort"}
                onChange={(event) => setPath(event.target.checked ? "abort" : "happy")}
              />
              <span>Try cancel / refund</span>
            </label>
          </article>

          <article className="card">
            <h2>Supported coins</h2>
            <p className="hint">
              {status?.prototype ?? "Unaudited prototype"}. Mainnet is refused. Live chain
              connections are not wired yet.
            </p>
            {pairs.map((item) => (
              <details key={item.id} className="pair-details">
                <summary>
                  {item.base_asset} ↔ {item.quote_asset}
                </summary>
                <p>
                  <strong>How it works.</strong> {item.construction}
                </p>
                <p>
                  <strong>Safety checks.</strong> {item.network_guardrails}
                </p>
                <p>
                  <strong>Status.</strong> {item.status}
                </p>
                <p>
                  <strong>Live connection.</strong> {item.live_boundary}
                </p>
              </details>
            ))}
          </article>

          <article className="card">
            <h2>Swap journal</h2>
            {!lastReport && <p className="hint">Run a swap to see the recovery journal.</p>}
            {lastReport && (
              <>
                <p className="hint">{lastReport.honesty_note}</p>
                <JournalBlock title="Join journal" journal={lastReport.taker_journal} />
                <JournalBlock title="Offer journal" journal={lastReport.maker_journal} />
              </>
            )}
          </article>
        </section>
      )}

      <nav className="bottom-nav" aria-label="Primary">
        <button
          type="button"
          className={tab === "swap" ? "active" : ""}
          onClick={() => setTab("swap")}
        >
          Swap
        </button>
        <button
          type="button"
          className={tab === "p2p" ? "active" : ""}
          onClick={() => setTab("p2p")}
        >
          P2P
        </button>
        <button
          type="button"
          className={tab === "more" ? "active" : ""}
          onClick={() => setTab("more")}
        >
          More
        </button>
      </nav>
    </div>
  );
}

function PriceBar({
  cacheLive,
  fetchedAt,
  now,
  busy,
  error,
  onRefresh,
}: {
  cacheLive: boolean;
  fetchedAt: number | null;
  now: number;
  busy: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  const stamp = fetchedAt ? formatUpdatedAgo(fetchedAt, now) : null;
  const label = busy
    ? "Updating prices…"
    : cacheLive && stamp
      ? `Live · updated ${stamp}`
      : stamp
        ? `Cached · updated ${stamp}`
        : "Manual / Cached";
  return (
    <div className="price-bar">
      <span>{error && !fetchedAt ? "Manual / Cached" : label}</span>
      <button className="refresh" type="button" onClick={onRefresh} disabled={busy}>
        Refresh
      </button>
    </div>
  );
}

function RateChip({
  baseAsset,
  rate,
  mode,
  canUseLive,
  editing,
  draft,
  onDraft,
  onEdit,
  onCommit,
  onUseLive,
}: {
  baseAsset: string;
  rate: number;
  mode: "live" | "cached" | "manual";
  canUseLive: boolean;
  editing: boolean;
  draft: string;
  onDraft: (value: string) => void;
  onEdit: () => void;
  onCommit: () => void;
  onUseLive: () => void;
}) {
  const label = mode === "live" ? "Live" : mode === "cached" ? "Cached" : "Manual";
  return (
    <div className="rate-row">
      <span>{label} rate</span>
      <div className="rate-actions">
        {editing ? (
          <input
            className="rate-input"
            inputMode="decimal"
            value={draft}
            onChange={(event) => onDraft(event.target.value)}
            onBlur={onCommit}
            onKeyDown={(event) => {
              if (event.key === "Enter") onCommit();
            }}
            aria-label={`${label} rate for ${baseAsset}`}
            autoFocus
          />
        ) : (
          <button className="rate-chip" type="button" onClick={onEdit}>
            {formatRateChip(baseAsset, rate)}
          </button>
        )}
        {canUseLive && !editing && (
          <button className="refresh" type="button" onClick={onUseLive}>
            Use live
          </button>
        )}
      </div>
    </div>
  );
}

function AmountBox({
  label,
  coins,
  selected,
  onSelect,
  amount,
  onAmount,
  usd,
}: {
  label: string;
  coins: string[];
  selected: string;
  onSelect?: (asset: string) => void;
  amount: string;
  onAmount: (value: string) => void;
  usd?: string | null;
}) {
  return (
    <div className="amount-box">
      <div className="amount-head">
        <span>{label}</span>
        {onSelect ? (
          <div className="coin-row" role="listbox" aria-label={`${label} coin`}>
            {coins.map((coin) => (
              <button
                key={coin}
                type="button"
                className={coin === selected ? "coin active" : "coin"}
                onClick={() => onSelect(coin)}
              >
                {coin}
              </button>
            ))}
          </div>
        ) : (
          <span className="coin locked">{selected}</span>
        )}
      </div>
      <input
        className="amount-input"
        inputMode="decimal"
        value={amount}
        onChange={(event) => onAmount(event.target.value)}
        aria-label={`${label} amount`}
      />
      <p className="usd-line">{usd ?? "USD price unavailable"}</p>
    </div>
  );
}

function ResultCard({
  progress,
  report,
  side,
  showDetails,
  onToggleDetails,
  onNewSwap,
}: {
  progress: string | null;
  report: SwapReport | null;
  side: ResultSide;
  showDetails: boolean;
  onToggleDetails: () => void;
  onNewSwap: () => void;
}) {
  const complete = Boolean(report);
  const cancelled = report ? report.path !== "happy" : false;
  const gotAmount = report
    ? side === "got-zkas"
      ? formatAmount(report.taker_quote, report.quote_asset)
      : formatAmount(report.maker_base, report.base_asset)
    : null;

  return (
    <article className={`result-card ${complete ? "done" : ""}`}>
      <p className="result-kicker">{complete ? (cancelled ? "Refunded" : "Done") : "In progress"}</p>
      <h2>{complete && report ? resultTitle(report) : (progress ?? "Swapping")}</h2>
      {report && !cancelled && gotAmount && <p className="result-line">You got {gotAmount}</p>}
      {report && cancelled && (
        <p className="result-line">Coins were returned. Nothing was swapped.</p>
      )}
      {report && showDetails && (
        <div className="balances">
          <Balance
            label={`You hold ${side === "got-zkas" ? report.quote_asset : report.base_asset}`}
            value={
              side === "got-zkas"
                ? formatAmount(report.taker_quote, report.quote_asset)
                : formatAmount(report.maker_base, report.base_asset)
            }
          />
          <Balance
            label={`You hold ${side === "got-zkas" ? report.base_asset : report.quote_asset}`}
            value={
              side === "got-zkas"
                ? formatAmount(report.taker_base, report.base_asset)
                : formatAmount(report.maker_quote, report.quote_asset)
            }
          />
          <Balance
            label={`Other side ${report.base_asset}`}
            value={formatAmount(
              side === "got-zkas" ? report.maker_base : report.taker_base,
              report.base_asset,
            )}
          />
          <Balance
            label={`Other side ${report.quote_asset}`}
            value={formatAmount(
              side === "got-zkas" ? report.maker_quote : report.taker_quote,
              report.quote_asset,
            )}
          />
        </div>
      )}
      {complete && (
        <div className="row-actions">
          <button className="primary" type="button" onClick={onNewSwap}>
            New Swap
          </button>
          <button className="ghost" type="button" onClick={onToggleDetails}>
            {showDetails ? "Hide details" : "View details"}
          </button>
        </div>
      )}
    </article>
  );
}

function Balance({ label, value }: { label: string; value: string }) {
  return (
    <div className="balance">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function JournalBlock({
  title,
  journal,
}: {
  title: string;
  journal: SwapReport["maker_journal"];
}) {
  if (!journal.json) {
    return (
      <details>
        <summary>{title} journal unavailable</summary>
      </details>
    );
  }
  return (
    <details>
      <summary>
        {title}
        {journal.state ? ` · ${journal.state.replaceAll("_", " ")}` : ""}
      </summary>
      <p className="hint">Recovery data stays on this device. Secret shares are hidden.</p>
      <pre>{journal.json}</pre>
    </details>
  );
}

function resultTitle(report: SwapReport): string {
  return report.path === "happy" ? "Swap Complete!" : "Swap cancelled";
}

function progressFromEvent(event: SessionEvent): string {
  if (event.kind === "listening") return "Waiting for other person…";
  if (event.kind === "connecting") return "Connecting";
  return "Swapping";
}

function friendlyError(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function friendlyBanner(message: string): string {
  if (message.includes("browser preview cannot run swaps")) {
    return "Install the app to run a swap.";
  }
  if (message.includes("maker listener cancelled")) {
    return "Offer cancelled.";
  }
  if (message.includes("maker listener is already running")) {
    return "An offer is already waiting.";
  }
  return message;
}

function pairFromTicket(ticket: string): string | null {
  const trimmed = ticket.trim();
  if (!trimmed.startsWith("zovticket")) return null;
  try {
    const hex = trimmed.slice("zovticket".length);
    if (hex.length === 0 || hex.length % 2 !== 0) return null;
    const bytes = new Uint8Array(hex.length / 2);
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
    }
    const parsed = JSON.parse(new TextDecoder().decode(bytes)) as { pair?: string };
    return typeof parsed.pair === "string" ? parsed.pair : null;
  } catch {
    return null;
  }
}
