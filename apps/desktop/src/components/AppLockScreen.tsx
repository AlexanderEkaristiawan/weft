import { useEffect, useRef, useState, type FormEvent } from "react";
import { Lock } from "lucide-react";
import { verifyAppLockPin } from "../appLock";

export interface AppLockScreenProps {
  onUnlock: () => void;
}

export function AppLockScreen({ onUnlock }: AppLockScreenProps) {
  const [pin, setPin] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!pin || checking) return;
    setChecking(true);
    setError(null);
    try {
      const ok = await verifyAppLockPin(pin);
      if (ok) {
        setPin("");
        onUnlock();
      } else {
        setError("Incorrect PIN. Please try again.");
        setPin("");
        inputRef.current?.focus();
      }
    } finally {
      setChecking(false);
    }
  }

  return (
    <div
      className="app-lock-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="app-lock-title"
    >
      <form className="app-lock-card" onSubmit={(e) => void handleSubmit(e)}>
        <div className="app-lock-icon" aria-hidden="true">
          <Lock size={22} />
        </div>
        <h1 id="app-lock-title" className="app-lock-title">
          Weft is locked
        </h1>
        <p className="app-lock-subtitle">Enter your PIN to unlock.</p>
        <input
          ref={inputRef}
          type="password"
          inputMode="numeric"
          autoComplete="current-password"
          className="field-input app-lock-input"
          placeholder="PIN"
          aria-label="PIN"
          aria-invalid={error ? "true" : undefined}
          value={pin}
          onChange={(e) => {
            setPin(e.target.value);
            if (error) setError(null);
          }}
          disabled={checking}
        />
        {error && (
          <p className="inline-feedback-err app-lock-error" role="alert">
            {error}
          </p>
        )}
        <button
          type="submit"
          className="btn btn-primary app-lock-submit"
          disabled={!pin || checking}
        >
          {checking ? "Checking…" : "Unlock"}
        </button>
      </form>
    </div>
  );
}
