import { useEffect, useState } from "preact/hooks";
import { call, errorText } from "../ipc/client";
import { formatCountdown } from "../lib/dates";
import { phone, startPhone } from "../state/app";
import { Button } from "./controls";

/** QR code, typed code and who is connected. Starts pairing when it appears. */
export function Pairing({ onStop }: { onStop?: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [starting, setStarting] = useState(!phone.peek());
  const [now, setNow] = useState(Date.now());

  const begin = async () => {
    setError(null);
    setStarting(true);
    try {
      await startPhone();
      setNow(Date.now());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setStarting(false);
    }
  };
  useEffect(() => {
    if (!phone.peek()) void begin();
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);

  const s = phone.value;
  const left = s ? s.expires_at - now : 0;
  if (error)
    return (
      <div class="pairing">
        <p class="note bad" role="alert">
          {error}
        </p>
        <Button onClick={begin}>Try again</Button>
      </div>
    );
  if (!s || left <= 0)
    return (
      <div class="pairing">
        <p class="note">{starting ? "Making a code" : s ? "This code has run out." : "Phone scanning is stopped."}</p>
        {!starting && (
          <Button
            kind="primary"
            onClick={async () => {
              if (s) await call("phone_stop", {}).catch(() => {});
              await begin();
            }}
          >
            Make a new code
          </Button>
        )}
      </div>
    );
  return (
    <div class="pairing">
      <div class="qr" role="img" aria-label="QR code for the phone" dangerouslySetInnerHTML={{ __html: s.qr_svg }} />
      <div class="pairing-text">
        <p>Point the phone’s camera at the code. The phone must be on the same network as this PC.</p>
        <p class="note">The first time, the phone warns that the connection is not private. That is this PC answering. On iPhone: Show Details, then visit this website. On Android: Advanced, then Proceed.</p>
        <dl>
          <dt>By hand</dt>
          <dd class="address">{new URL(s.url).origin}</dd>
          <dt>Code</dt>
          <dd class="code">{s.code.replace(/^(\d{3})(\d{3})$/, "$1 $2")}</dd>
          <dt>Runs out in</dt>
          <dd>{formatCountdown(left)}</dd>
          <dt>Connected</dt>
          <dd aria-live="polite">{s.phones.length ? s.phones.join(", ") : "No phone yet"}</dd>
        </dl>
        <Button
          onClick={async () => {
            try {
              await call("phone_stop", {});
              phone.value = null;
              onStop?.();
            } catch (e) {
              setError(errorText(e));
            }
          }}
        >
          Stop
        </Button>
      </div>
    </div>
  );
}
