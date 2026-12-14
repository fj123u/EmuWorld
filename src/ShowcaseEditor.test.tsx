import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { ShowcaseEditor } from "./ShowcaseEditor";
import { EMPTY_SHOWCASE } from "./profileShowcase";

const UNLOCKED = [
  { id: "a1", name: "Un", icon: "1" },
  { id: "a2", name: "Deux", icon: "2" },
  { id: "a3", name: "Trois", icon: "3" },
  { id: "a4", name: "Quatre", icon: "4" },
];

function setup(over: Partial<React.ComponentProps<typeof ShowcaseEditor>> = {}) {
  const onSave = vi.fn().mockResolvedValue(undefined);
  const utils = render(
    <ShowcaseEditor initial={null} games={[{ console: "SNES", name: "Zelda" }]} unlocked={UNLOCKED} onSave={onSave} {...over} />,
  );
  return { onSave, ...utils };
}

describe("ShowcaseEditor", () => {
  it("cuts a 170-character bio to 160 and shows 160/160", () => {
    const { container } = setup();
    const ta = container.querySelector("textarea") as HTMLTextAreaElement;
    fireEvent.change(ta, { target: { value: "x".repeat(170) } });
    expect(ta.value).toHaveLength(160);
    expect(container.querySelector(".showcase-editor__counter")!.textContent).toBe("160/160");
  });

  it("disables the 4th badge once 3 are selected", () => {
    const { container } = setup();
    const toggles = Array.from(container.querySelectorAll<HTMLButtonElement>(".showcase-editor__badge"));
    expect(toggles).toHaveLength(4);
    fireEvent.click(toggles[0]);
    fireEvent.click(toggles[1]);
    fireEvent.click(toggles[2]);
    expect(toggles[3].disabled).toBe(true);
    expect(toggles[0].disabled).toBe(false);
  });

  it("saves the chosen banner", async () => {
    const { container, onSave } = setup();
    fireEvent.click(container.querySelector('[data-banner="ocean"]')!);
    fireEvent.click(container.querySelector(".showcase-editor__save")!);
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
    expect(onSave.mock.calls[0][0].banner).toBe("ocean");
  });

  it("keeps what was typed when the save is refused", async () => {
    const onSave = vi.fn().mockRejectedValue(new Error("new row violates row-level security policy"));
    const { container } = setup({ onSave });
    const ta = container.querySelector("textarea") as HTMLTextAreaElement;
    fireEvent.change(ta, { target: { value: "ma bio" } });
    fireEvent.click(container.querySelector(".showcase-editor__save")!);
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    await waitFor(() => expect((container.querySelector(".showcase-editor__save") as HTMLButtonElement).disabled).toBe(false));
    expect(ta.value).toBe("ma bio");
  });

  it("still lists a pinned game that left the library, plus none", () => {
    const { container } = setup({ initial: { ...EMPTY_SHOWCASE, pinned: { console: "SNES", name: "Old Game" } } });
    const opts = Array.from(container.querySelectorAll("select option"));
    expect(opts.some((o) => o.textContent!.includes("Old Game"))).toBe(true);
    expect(opts.some((o) => (o as HTMLOptionElement).value === "")).toBe(true);
    expect(screen.getByDisplayValue(/Old Game/)).toBeTruthy();
  });

  it("does not count a selected badge that is no longer listed toward the limit", () => {
    const { container } = setup({ initial: { ...EMPTY_SHOWCASE, badges: ["gone", "a1"] } });
    const toggles = Array.from(container.querySelectorAll<HTMLButtonElement>(".showcase-editor__badge"));
    expect(toggles[0].getAttribute("aria-pressed")).toBe("true");
    expect(toggles[2].disabled).toBe(false);
    fireEvent.click(toggles[1]);
    fireEvent.click(toggles[2]);
    expect(toggles[2].getAttribute("aria-pressed")).toBe("true");
    expect(toggles[3].disabled).toBe(true);
  });

  it("leaves the bio length to the code-point cut (no maxLength on the textarea)", () => {
    const { container } = setup();
    expect(container.querySelector("textarea")!.hasAttribute("maxlength")).toBe(false);
  });
});
