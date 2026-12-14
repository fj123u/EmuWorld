import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { ShowcaseView } from "./ShowcaseView";
import { BANNER_STYLES } from "./profileShowcase";

const ACHIEVEMENTS = [{ id: "library_10", name: "Collectionneur", icon: "📚" }];

const FULL = {
  banner: "grape" as const,
  bio: "<b>salut</b>\nça va",
  pinned: { console: "PlayStation 3", name: "Adventure Time" },
  badges: ["library_10", "gone"],
};

describe("ShowcaseView", () => {
  it.each(["banner", "body"] as const)("renders nothing without a showcase (%s)", (part) => {
    const { container } = render(<ShowcaseView part={part} showcase={null} achievements={ACHIEVEMENTS} />);
    expect(container.innerHTML).toBe("");
  });

  it.each(["banner", "body"] as const)("renders nothing for an empty showcase (%s)", (part) => {
    const { container } = render(
      <ShowcaseView part={part} showcase={{ banner: null, bio: "", pinned: null, badges: [] }} achievements={ACHIEVEMENTS} />,
    );
    expect(container.innerHTML).toBe("");
  });

  it("banner part shows only the gradient strip", () => {
    const { container } = render(<ShowcaseView part="banner" showcase={FULL} achievements={ACHIEVEMENTS} />);
    const banner = container.querySelector(".showcase__banner") as HTMLElement;
    expect(banner.style.background).toContain("linear-gradient");
    expect(container.textContent).toBe("");
    expect(BANNER_STYLES.find((b) => b.id === "grape")).toBeTruthy();
  });

  it("body part shows literal bio, pinned game and only known badges, no banner", () => {
    const { container } = render(<ShowcaseView part="body" showcase={FULL} achievements={ACHIEVEMENTS} />);
    expect(container.querySelector("b")).toBeNull();
    expect(container.textContent).toContain("<b>salut</b>");
    expect(screen.getByText("Adventure Time")).toBeTruthy();
    expect(screen.getByText("PlayStation 3")).toBeTruthy();
    expect(screen.getByText("Collectionneur")).toBeTruthy();
    expect(container.querySelectorAll(".showcase__badge")).toHaveLength(1);
    expect(container.querySelector(".showcase__banner")).toBeNull();
  });
});
