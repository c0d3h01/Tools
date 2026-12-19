import { describe, expect, test } from "vitest";
import { cssTimeToMs } from "../../src/lib/css-time";

describe("CSS time to milliseconds", () => {
  test("preserves millisecond tokens", () => {
    expect(cssTimeToMs("515ms")).toBe(515);
    expect(cssTimeToMs(" 0ms ")).toBe(0);
  });
  test("converts seconds, including minified tokens", () => {
    expect(cssTimeToMs(".515s")).toBe(515);
    expect(cssTimeToMs(" 1.5s ")).toBe(1500);
  });
});
