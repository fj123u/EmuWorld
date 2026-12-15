import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import en from "./i18n/en";
import { ForgotPasswordForm, NewPasswordModal } from "./PasswordResetWindows";

function forgot(over: Partial<React.ComponentProps<typeof ForgotPasswordForm>> = {}) {
  const onSend = vi.fn().mockResolvedValue(null);
  const onBack = vi.fn();
  const utils = render(<ForgotPasswordForm initialEmail="" onSend={onSend} onBack={onBack} {...over} />);
  const email = utils.container.querySelector('input[type="email"]') as HTMLInputElement;
  const send = screen.getByRole("button", { name: en.login.sendResetLink });
  return { onSend, onBack, email, send, ...utils };
}

function newPassword(over: Partial<React.ComponentProps<typeof NewPasswordModal>> = {}) {
  const onSave = vi.fn().mockResolvedValue(null);
  const onClose = vi.fn();
  const utils = render(<NewPasswordModal onSave={onSave} onClose={onClose} {...over} />);
  const [pass, confirm] = Array.from(utils.container.querySelectorAll('input[type="password"]')) as HTMLInputElement[];
  const save = screen.getByRole("button", { name: en.login.saveNewPassword });
  return { onSave, onClose, pass, confirm, save, ...utils };
}

describe("ForgotPasswordForm", () => {
  it("starts with the e-mail typed in the sign-in form", () => {
    const { email } = forgot({ initialEmail: "a@b.c" });
    expect(email.value).toBe("a@b.c");
  });

  it("asks for a real e-mail and sends nothing", () => {
    const { email, send, onSend } = forgot();
    fireEvent.change(email, { target: { value: "abc" } });
    fireEvent.click(send);
    expect(screen.getByText(en.auth.resetEmailMissing)).toBeTruthy();
    expect(onSend).not.toHaveBeenCalled();
  });

  it("sends once, even on a double click, then says to open the link on this PC", async () => {
    let finish: (v: string | null) => void = () => {};
    const onSend = vi.fn(() => new Promise<string | null>((r) => { finish = r; }));
    const { email, send } = forgot({ onSend });
    fireEvent.change(email, { target: { value: "a@b.c" } });
    fireEvent.click(send);
    fireEvent.click(send);
    expect(onSend).toHaveBeenCalledTimes(1);
    expect(onSend).toHaveBeenCalledWith("a@b.c");
    finish(null);
    await waitFor(() => expect(screen.getByText(en.login.resetSent)).toBeTruthy());
    expect(screen.queryByRole("button", { name: en.login.sendResetLink })).toBeNull();
  });

  it("shows the error when the e-mail could not be sent", async () => {
    const { email, send } = forgot({ onSend: vi.fn().mockResolvedValue("Le serveur ne répond pas") });
    fireEvent.change(email, { target: { value: "a@b.c" } });
    fireEvent.click(send);
    await waitFor(() => expect(screen.getByText("Le serveur ne répond pas")).toBeTruthy());
  });

  it("goes back to the sign-in form", () => {
    const { onBack } = forgot();
    fireEvent.click(screen.getByRole("button", { name: en.login.backToSignIn }));
    expect(onBack).toHaveBeenCalled();
  });

  it("is reachable with the gamepad", () => {
    const { container } = forgot();
    container.querySelectorAll("input, button").forEach((el) => expect(el.classList.contains("gamepad-nav-item")).toBe(true));
  });
});

describe("NewPasswordModal", () => {
  it("refuses a too short or mismatched password without saving", async () => {
    const { pass, confirm, save, onSave } = newPassword();
    fireEvent.change(pass, { target: { value: "12345" } });
    fireEvent.change(confirm, { target: { value: "12345" } });
    fireEvent.click(save);
    await waitFor(() => expect(screen.getByText(en.auth.passwordTooShort)).toBeTruthy());
    fireEvent.change(pass, { target: { value: "secret1" } });
    fireEvent.change(confirm, { target: { value: "secret2" } });
    fireEvent.click(save);
    await waitFor(() => expect(screen.getByText(en.auth.passwordMismatch)).toBeTruthy());
    expect(onSave).not.toHaveBeenCalled();
  });

  it("saves once and closes when it worked", async () => {
    const { pass, confirm, save, onSave, onClose } = newPassword();
    fireEvent.change(pass, { target: { value: "secret1" } });
    fireEvent.change(confirm, { target: { value: "secret1" } });
    fireEvent.click(save);
    fireEvent.click(save);
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith("secret1");
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("keeps the window open with the error when saving failed", async () => {
    const { pass, confirm, save, onClose } = newPassword({ onSave: vi.fn().mockResolvedValue("Mot de passe refusé") });
    fireEvent.change(pass, { target: { value: "secret1" } });
    fireEvent.change(confirm, { target: { value: "secret1" } });
    fireEvent.click(save);
    await waitFor(() => expect(screen.getByText("Mot de passe refusé")).toBeTruthy());
    expect(onClose).not.toHaveBeenCalled();
  });

  it("is reachable with the gamepad", () => {
    const { container } = newPassword();
    container.querySelectorAll("input, button").forEach((el) => expect(el.classList.contains("gamepad-nav-item")).toBe(true));
  });
});
