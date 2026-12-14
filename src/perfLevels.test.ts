import { describe, expect, it } from "vitest";
import { formatGb, formatSession, percentOf, perfLevel } from "./perfLevels";

describe("perf levels", () => {
  it("is normal below 80 %, warns from 80 to 95 %, is high above", () => {
    expect(perfLevel(79.9)).toBe("ok");
    expect(perfLevel(80)).toBe("warn");
    expect(perfLevel(95)).toBe("warn");
    expect(perfLevel(95.1)).toBe("high");
  });

  it("never divides by a zero total", () => {
    expect(percentOf(4, 16)).toBe(25);
    expect(percentOf(5, 0)).toBe(0);
  });

  it("formats gigabytes and the session time", () => {
    expect(formatGb(1610612736)).toBe("1.5");
    expect(formatSession(3909)).toBe("1:05:09");
    expect(formatSession(59)).toBe("0:00:59");
  });
});
