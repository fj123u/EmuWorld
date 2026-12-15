// "Mot de passe oublié ?" (logic in passwordReset.ts; not named PasswordReset.tsx,
// which Windows would confuse with it): the form shown inside the
// login window, and the window that asks for the new password once the
// reset link has brought the player back into the app.
import { useRef, useState } from "react";
import { motion } from "framer-motion";
import { AlertCircle, CheckCircle2, Lock, Mail, X } from "lucide-react";
import { useTranslation } from "./i18n";
import { emailProblem, newPasswordProblem } from "./passwordReset";

/** Runs `task` unless one is already running (double clicks send once). */
function useOnce() {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const run = async (task: () => Promise<void>) => {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    try {
      await task();
    } finally {
      running.current = false;
      setBusy(false);
    }
  };
  return { busy, run };
}

export function ForgotPasswordForm({
  initialEmail,
  onSend,
  onBack,
}: {
  initialEmail: string;
  onSend(email: string): Promise<string | null>;
  onBack(): void;
}) {
  const { t } = useTranslation();
  const [email, setEmail] = useState(initialEmail);
  const [error, setError] = useState<string | null>(null);
  const [sent, setSent] = useState(false);
  const { busy, run } = useOnce();

  const send = () =>
    run(async () => {
      const problem = emailProblem(email);
      if (problem) {
        setError(t(problem));
        return;
      }
      setError(null);
      const failure = await onSend(email.trim());
      if (failure) setError(failure);
      else setSent(true);
    });

  return (
    <div className="login-modal__forgot">
      <div className="login-modal__header">
        <h2 className="login-modal__title">{t("login.forgotTitle")}</h2>
        <p className="login-modal__subtitle">{t("login.forgotSubtitle")}</p>
      </div>
      {error && (
        <div className="login-modal__error">
          <AlertCircle size={14} />
          {error}
        </div>
      )}
      {sent ? (
        <div className="login-modal__notice">
          <CheckCircle2 size={16} />
          {t("login.resetSent")}
        </div>
      ) : (
        <div className="login-modal__form">
          <div className="login-modal__field">
            <Mail size={16} className="login-modal__field-icon" />
            <input
              type="email"
              placeholder={t("login.emailPlaceholder")}
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && send()}
              className="login-modal__input gamepad-nav-item"
              autoFocus
            />
          </div>
          <button className="login-modal__submit gamepad-nav-item" onClick={send} disabled={busy}>
            {busy ? t("login.loading") : t("login.sendResetLink")}
          </button>
        </div>
      )}
      <div className="login-modal__footer">
        <button className="login-modal__switch gamepad-nav-item" onClick={onBack}>
          {t("login.backToSignIn")}
        </button>
      </div>
    </div>
  );
}

export function NewPasswordModal({
  onSave,
  onClose,
}: {
  onSave(password: string): Promise<string | null>;
  onClose(): void;
}) {
  const { t } = useTranslation();
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);
  const { busy, run } = useOnce();

  const save = () =>
    run(async () => {
      const problem = newPasswordProblem(password, confirm);
      if (problem) {
        setError(t(problem));
        return;
      }
      setError(null);
      const failure = await onSave(password);
      if (failure) setError(failure);
      else onClose();
    });

  return (
    <motion.div className="login-overlay" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
      <motion.div
        className="login-modal"
        role="dialog"
        aria-label={t("login.newPasswordTitle")}
        initial={{ opacity: 0, scale: 0.9, y: 20 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.9, y: 20 }}
      >
        <button className="login-modal__close gamepad-nav-item" onClick={onClose} aria-label={t("common.close")}>
          <X size={16} />
        </button>
        <div className="login-modal__header">
          <h2 className="login-modal__title">{t("login.newPasswordTitle")}</h2>
          <p className="login-modal__subtitle">{t("login.newPasswordSubtitle")}</p>
        </div>
        {error && (
          <div className="login-modal__error">
            <AlertCircle size={14} />
            {error}
          </div>
        )}
        <div className="login-modal__form">
          <div className="login-modal__field">
            <Lock size={16} className="login-modal__field-icon" />
            <input
              type="password"
              placeholder={t("login.newPasswordPlaceholder")}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              className="login-modal__input gamepad-nav-item"
              autoComplete="new-password"
              autoFocus
            />
          </div>
          <div className="login-modal__field">
            <Lock size={16} className="login-modal__field-icon" />
            <input
              type="password"
              placeholder={t("login.confirmPasswordPlaceholder")}
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && save()}
              className="login-modal__input gamepad-nav-item"
              autoComplete="new-password"
            />
          </div>
          <button className="login-modal__submit gamepad-nav-item" onClick={save} disabled={busy}>
            {busy ? t("login.loading") : t("login.saveNewPassword")}
          </button>
        </div>
      </motion.div>
    </motion.div>
  );
}
