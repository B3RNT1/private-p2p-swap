import { useEffect, useMemo, useState } from "react";
import {
  cancelMaker,
  connectTaker,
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
import { QrTicket } from "./QrTicket";
import type {
  AppStatus,
  MakerStatus,
  PairInfo,
  SessionEvent,
  SwapPath,
  SwapReport,
} from "./types";

type Tab = "pairs" | "swap" | "peer";

const DEFAULT_BASE = 100_000_000;
const DEFAULT_QUOTE = 50_000_000;

export default function App() {
  const native = isTauriRuntime();
  const [tab, setTab] = useState<Tab>("pairs");
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [pairs, setPairs] = useState<PairInfo[]>([]);
  const [pair, setPair] = useState("kas-zkas");
  const [path, setPath] = useState<SwapPath>("happy");
  const [baseAmount, setBaseAmount] = useState(DEFAULT_BASE);
  const [quoteAmount, setQuoteAmount] = useState(DEFAULT_QUOTE);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<SwapReport | null>(null);
  const [events, setEvents] = useState<SessionEvent[]>([]);
  const [maker, setMaker] = useState<MakerStatus | null>(null);
  const [ticketInput, setTicketInput] = useState("");
  const [copied, setCopied] = useState(false);

  const selected = useMemo(
    () => pairs.find((item) => item.id === pair) ?? pairs[0],
    [pairs, pair],
  );

  useEffect(() => {
    void (async () => {
      try {
        const [nextStatus, nextPairs] = await Promise.all([getAppStatus(), listPairs()]);
        setStatus(nextStatus);
        setPairs(nextPairs);
        if (nextPairs[0]) setPair(nextPairs[0].id);
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    })();
  }, []);

  useEffect(() => {
    let unlistenEvents: (() => void) | undefined;
    let unlistenDone: (() => void) | undefined;
    void onSessionEvent((event) => {
      setEvents((current) => [...current, event]);
      if (event.ticket) {
        void getMakerStatus().then(setMaker);
      }
    }).then((fn) => {
      unlistenEvents = fn;
    });
    void onMakerComplete(() => {
      void getMakerStatus().then(setMaker);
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
      void getMakerStatus().then(setMaker);
    }, 750);
    return () => window.clearInterval(timer);
  }, [maker?.active]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function copyTicket() {
    if (!maker?.ticket) return;
    await navigator.clipboard.writeText(maker.ticket);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  }

  return (
    <div className="shell">
      <header className="hero">
        <p className="eyebrow">zero-fee · non-custodial · peer-to-peer</p>
        <h1>Zovereign Swap</h1>
        <div className="badge">{status?.network_badge ?? "Simnet / Prototype — Mainnet Refused"}</div>
        <p className="lede">
          {status?.prototype ?? "v0.1 unaudited prototype"}. Live mainnet and RPC execution are
          not wired. Testers run local/simnet engines and real iroh sessions only.
        </p>
        {!native && (
          <p className="preview-guard">
            Browser preview: pair metadata is shown for UI checks. Swap buttons need the native
            Tauri runtime and the real Rust crates.
          </p>
        )}
      </header>

      <nav className="tabs" aria-label="Primary">
        <button className={tab === "pairs" ? "active" : ""} onClick={() => setTab("pairs")}>
          Pairs
        </button>
        <button className={tab === "swap" ? "active" : ""} onClick={() => setTab("swap")}>
          Swap
        </button>
        <button className={tab === "peer" ? "active" : ""} onClick={() => setTab("peer")}>
          2-Peer
        </button>
      </nav>

      {error && <p className="error banner">{error}</p>}

      {tab === "pairs" && (
        <section className="stack">
          {native && <p className="muted">{status?.integration_note}</p>}
          {pairs.map((item) => (
            <article key={item.id} className="card">
              <div className="card-head">
                <h2>
                  {item.base_asset} ↔ {item.quote_asset}
                </h2>
                <span className="chip">{item.id}</span>
              </div>
              <p>
                <strong>Construction.</strong> {item.construction}
              </p>
              <p>
                <strong>Guardrails.</strong> {item.network_guardrails}
              </p>
              <p>
                <strong>Status.</strong> {item.status}
              </p>
              <p>
                <strong>Live RPC boundary.</strong> {item.live_boundary}
              </p>
            </article>
          ))}
        </section>
      )}

      {tab === "swap" && (
        <section className="stack">
          <article className="card">
            <h2>One-tap swap runner</h2>
            <p className="muted">
              Runs the real EngineRegistry local/simnet path or an in-process 2-peer iroh demo.
              Amounts below apply to the live P2P demo.
            </p>
            <PairPicker pairs={pairs} pair={pair} onPair={setPair} />
            <PathPicker path={path} onPath={setPath} />
            <AmountFields
              baseAsset={selected?.base_asset ?? "BASE"}
              baseAmount={baseAmount}
              quoteAmount={quoteAmount}
              onBase={setBaseAmount}
              onQuote={setQuoteAmount}
            />
            <div className="actions">
              <button
                disabled={busy || !native}
                onClick={() =>
                  run(async () => {
                    setEvents([]);
                    setReport(await runLocalDemo(pair, path));
                  })
                }
              >
                Local simnet {path}
              </button>
              <button
                disabled={busy || !native}
                onClick={() =>
                  run(async () => {
                    setEvents([]);
                    setReport(await runP2pDemo(pair, path, baseAmount, quoteAmount));
                  })
                }
              >
                Live iroh {path}
              </button>
            </div>
          </article>
          <EventLog events={events} />
          {report && <ReportView report={report} />}
        </section>
      )}

      {tab === "peer" && (
        <section className="stack">
          <article className="card">
            <h2>Maker · listen</h2>
            <p className="muted">{status?.transport_note}</p>
            <PairPicker pairs={pairs} pair={pair} onPair={setPair} />
            <PathPicker path={path} onPath={setPath} />
            <AmountFields
              baseAsset={selected?.base_asset ?? "BASE"}
              baseAmount={baseAmount}
              quoteAmount={quoteAmount}
              onBase={setBaseAmount}
              onQuote={setQuoteAmount}
            />
            <div className="actions">
              <button
                disabled={busy || !native || maker?.active}
                onClick={() =>
                  run(async () => {
                    setEvents([]);
                    setReport(null);
                    setMaker(
                      await startMakerListen(pair, path, baseAmount, quoteAmount),
                    );
                  })
                }
              >
                Start maker listener
              </button>
              <button
                className="ghost"
                disabled={!maker?.active}
                onClick={() => run(async () => setMaker(await cancelMaker()))}
              >
                Cancel
              </button>
            </div>
            {maker?.ticket && (
              <div className="ticket-box">
                <p className="ticket">{maker.ticket}</p>
                <button onClick={() => void copyTicket()}>{copied ? "Copied" : "Copy ticket"}</button>
                <QrTicket value={maker.ticket} />
              </div>
            )}
            {maker?.error && <p className="error">{maker.error}</p>}
            {maker?.report && <ReportView report={maker.report} />}
          </article>

          <article className="card">
            <h2>Taker · connect</h2>
            <p className="muted">
              Paste a <code>zovticket…</code> from the maker. Both devices must share a reachable
              LAN because this prototype disables iroh relays.
            </p>
            <PathPicker path={path} onPath={setPath} />
            <label className="field">
              Maker ticket
              <textarea
                value={ticketInput}
                onChange={(event) => setTicketInput(event.target.value)}
                placeholder="zovticket..."
                rows={5}
              />
            </label>
            <button
              disabled={busy || !native || ticketInput.trim().length === 0}
              onClick={() =>
                run(async () => {
                  setEvents([]);
                  setReport(
                    await connectTaker(ticketInput, path, baseAmount, quoteAmount),
                  );
                })
              }
            >
              Connect as taker
            </button>
          </article>
          <EventLog events={events} />
          {report && <ReportView report={report} />}
        </section>
      )}
    </div>
  );
}

function PairPicker({
  pairs,
  pair,
  onPair,
}: {
  pairs: PairInfo[];
  pair: string;
  onPair: (value: string) => void;
}) {
  return (
    <label className="field">
      Pair
      <select value={pair} onChange={(event) => onPair(event.target.value)}>
        {pairs.map((item) => (
          <option key={item.id} value={item.id}>
            {item.base_asset}/{item.quote_asset} · {item.id}
          </option>
        ))}
      </select>
    </label>
  );
}

function PathPicker({
  path,
  onPath,
}: {
  path: SwapPath;
  onPath: (value: SwapPath) => void;
}) {
  return (
    <div className="path-picker" role="group" aria-label="Swap path">
      <button className={path === "happy" ? "active" : "ghost"} onClick={() => onPath("happy")}>
        Happy path
      </button>
      <button className={path === "abort" ? "active" : "ghost"} onClick={() => onPath("abort")}>
        Abort / refund
      </button>
    </div>
  );
}

function AmountFields({
  baseAsset,
  baseAmount,
  quoteAmount,
  onBase,
  onQuote,
}: {
  baseAsset: string;
  baseAmount: number;
  quoteAmount: number;
  onBase: (value: number) => void;
  onQuote: (value: number) => void;
}) {
  return (
    <div className="amounts">
      <label className="field">
        {baseAsset} amount
        <input
          type="number"
          min={1}
          value={baseAmount}
          onChange={(event) => onBase(Number(event.target.value))}
        />
      </label>
      <label className="field">
        ZKAS amount
        <input
          type="number"
          min={1}
          value={quoteAmount}
          onChange={(event) => onQuote(Number(event.target.value))}
        />
      </label>
    </div>
  );
}

function EventLog({ events }: { events: SessionEvent[] }) {
  if (events.length === 0) return null;
  return (
    <article className="card">
      <h2>Live state transitions</h2>
      <ol className="timeline">
        {events.map((event, index) => (
          <li key={`${event.kind}-${index}`}>
            <span className="chip">{event.role ?? event.kind}</span>
            <strong>{event.step ?? event.kind}</strong>
            <p>{event.detail}</p>
          </li>
        ))}
      </ol>
    </article>
  );
}

function ReportView({ report }: { report: SwapReport }) {
  return (
    <article className="card">
      <h2>Result · {report.path}</h2>
      <p className="muted">{report.honesty_note}</p>
      <ol className="timeline compact">
        {report.transitions.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      <div className="balances">
        <Balance label={`Maker ${report.base_asset}`} value={report.maker_base} />
        <Balance label="Maker ZKAS" value={report.maker_quote} />
        <Balance label={`Taker ${report.base_asset}`} value={report.taker_base} />
        <Balance label="Taker ZKAS" value={report.taker_quote} />
      </div>
      <JournalBlock title="Maker journal" journal={report.maker_journal} />
      <JournalBlock title="Taker journal" journal={report.taker_journal} />
    </article>
  );
}

function Balance({ label, value }: { label: string; value: number }) {
  return (
    <div className="balance">
      <span>{label}</span>
      <strong>{value.toLocaleString()}</strong>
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
        <summary>{title} unavailable on this peer</summary>
      </details>
    );
  }
  return (
    <details open>
      <summary>
        {title}
        {journal.state ? ` · ${journal.state}` : ""}
      </summary>
      <p className="muted">
        Local recovery share is redacted in this view. Journals stay on-device.
      </p>
      <pre>{journal.json}</pre>
    </details>
  );
}
