import { describe, expect, it } from "vitest";
import { displayPath, formatBytes, formatDuration, formatLongDuration, greeting, plural } from "./format";

describe("format", () => {
  it("hides the extended-length path prefix", () => {
    expect(displayPath("\\\\?\\C:\\Music")).toBe("C:\\Music");
    expect(displayPath("\\\\?\\UNC\\nas\\music")).toBe("\\\\nas\\music");
    expect(displayPath("/home/me")).toBe("/home/me");
  });

  it("formats durations", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(187_000)).toBe("3:07");
    expect(formatDuration(3_753_000)).toBe("1:02:33");
    expect(formatDuration(null)).toBe("--:--");
    expect(formatDuration(-1)).toBe("--:--");
  });

  it("formats long durations", () => {
    expect(formatLongDuration(4_620_000)).toBe("1 hr 17 min");
    expect(formatLongDuration(1_384_000)).toBe("23 min 4 sec");
    expect(formatLongDuration(9_000)).toBe("9 sec");
  });

  it("pluralises", () => {
    expect(plural(1, "song")).toBe("1 song");
    expect(plural(23, "song")).toBe("23 songs");
  });

  it("formats bytes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(10 * 1024 ** 3)).toBe("10 GB");
  });

  it("greets by time of day", () => {
    expect(greeting(new Date(2026, 0, 1, 9))).toBe("Good morning");
    expect(greeting(new Date(2026, 0, 1, 14))).toBe("Good afternoon");
    expect(greeting(new Date(2026, 0, 1, 20))).toBe("Good evening");
  });
});
