import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { ShowcaseView } from "./ShowcaseView";
import { BANNER_STYLES } from "./profileShowcase";

const ACHIEVEMENTS = [{ id: "library_10", name: "Collectionneur", icon: "📚" }];

describe("ShowcaseView", () => {
  it("renders nothing without a showcase", () => {
    const { container } = render(<ShowcaseView showcase={null} achievements={ACHIEVEMENTS} />);
    expect(container.innerHTML).toBe("");
  });

  it("renders nothing for an empty showcase", () => {
    const { container } = render(
      <ShowcaseView showcase={{ banner: null, bio: "", pinned: null, badges: [] }} achievements={ACHIEVEMENTS} />,
    );
    expect(container.innerHTML).toBe("");
  });

  it("shows banner, literal bio, pinned game and only known badges", () => {
    const { container } = render(
      <ShowcaseView
        showcase={{
          banner: "grape",
          bio: "<b>salut</b>\nça va",
          pinned: { console: "PlayStation 3", name: "Adventure Time" },
          badges: ["library_10", "gone"],
        }}
        achievements={ACHIEVEMENTS}
      />,
    );
    expect(container.querySelector("b")).toBeNull();
    expect(container.textContent).toContain("<b>salut</b>");
    expect(screen.getByText("Adventure Time")).toBeTruthy();
    expect(screen.getByText("PlayStation 3")).toBeTruthy();
    expect(screen.getByText("Collectionneur")).toBeTruthy();
    expect(container.querySelectorAll(".showcase__badge")).toHaveLength(1);
    const banner = container.querySelector(".showcase__banner") as HTMLElement;
    expect(banner.style.background).toContain("linear-gradient");
    expect(BANNER_STYLES.find((b) => b.id === "grape")).toBeTruthy();
  });
});
