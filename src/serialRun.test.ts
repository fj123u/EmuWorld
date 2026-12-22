import { describe, expect, it } from "vitest";
import { serialRun } from "./serialRun";

describe("serialRun", () => {
  it("runs again once when asked during a run, never twice at once", async () => {
    let active = 0, maxActive = 0, runs = 0;
    let release: () => void = () => {};
    const run = serialRun(async () => {
      runs++;
      active++;
      maxActive = Math.max(maxActive, active);
      await new Promise<void>((r) => (release = r));
      active--;
    });
    const first = run();
    void run(); // during the first run: kept for later
    void run(); // still a single extra run
    release();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
    release();
    await first;
    expect(runs).toBe(2);
    expect(maxActive).toBe(1);
  });

  it("keeps working after a failed run", async () => {
    let calls = 0;
    const run = serialRun(async () => {
      calls++;
      if (calls === 1) throw new Error("offline");
    });
    await expect(run()).rejects.toThrow("offline");
    await run();
    expect(calls).toBe(2);
  });
});
