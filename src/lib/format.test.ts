import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration, parsePort } from "./format";

describe("formatage", () => {
  it("formate les tailles en unités françaises", () => {
    expect(formatBytes(0)).toBe("0 o");
    expect(formatBytes(1536)).toMatch(/^1,5\sKo$/);
    expect(formatBytes(50 * 1024 * 1024)).toMatch(/^50\sMo$/);
  });

  it("formate les durées", () => {
    expect(formatDuration(null)).toBe("—");
    expect(formatDuration(42)).toBe("42 s");
    expect(formatDuration(3700)).toBe("1 h 1 min");
    expect(formatDuration(90000)).toBe("1 j 1 h");
  });

  it("valide les ports", () => {
    expect(parsePort("80")).toBe(80);
    expect(parsePort("")).toBeNull();
    expect(parsePort("70000")).toBeNull();
    expect(parsePort("12a")).toBeNull();
  });
});
