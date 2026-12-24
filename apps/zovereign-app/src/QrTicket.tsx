import { useEffect, useState } from "react";
import QRCode from "qrcode";

export function QrTicket({ value }: { value: string }) {
  const [svg, setSvg] = useState<string>("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    QRCode.toString(value, {
      type: "svg",
      margin: 1,
      width: 220,
      color: { dark: "#07110d", light: "#d7ffe9" },
    })
      .then((markup) => {
        if (!cancelled) {
          setSvg(markup);
          setError(null);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "QR render failed");
        }
      });
    return () => {
      cancelled = true;
    };
  }, [value]);

  if (error) {
    return <p className="error">{error}</p>;
  }
  if (!svg) {
    return <p className="muted">Rendering local QR…</p>;
  }
  return (
    <div
      className="qr-wrap"
      aria-label="Maker ticket QR code"
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
