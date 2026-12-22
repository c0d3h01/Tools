import { describe, expect, it } from "vitest";
import { describePages, parsePageList, parseRangeGroups, writePageList } from "~/engine/util/pages";

describe("parsePageList", () => {
  it("parses lists and ranges in written order", () => {
    expect(parsePageList("5, 1-3", 10)).toEqual([4, 0, 1, 2]);
  });
  it("supports open, reverse, last and parity ranges", () => {
    expect(parsePageList("8-", 10)).toEqual([7, 8, 9]);
    expect(parsePageList("-2", 10)).toEqual([0, 1]);
    expect(parsePageList("3-1", 10)).toEqual([2, 1, 0]);
    expect(parsePageList("last", 4)).toEqual([3]);
    expect(parsePageList("odd", 5)).toEqual([0, 2, 4]);
    expect(parsePageList("1 3 5", 5)).toEqual([0, 2, 4]);
  });
  it("defaults to all pages when empty", () => {
    expect(parsePageList("", 3)).toEqual([0, 1, 2]);
  });
  it("rejects pages outside the document", () => {
    expect(() => parsePageList("1, 12", 10)).toThrow(/Page 12 does not exist/);
    expect(() => parsePageList("abc", 10)).toThrow(/not a page/);
  });
  it("de-duplicates when asked", () => {
    expect(parsePageList("1-3, 2", 5, { unique: true })).toEqual([0, 1, 2]);
  });
});

describe("range groups and labels", () => {
  it("splits on commas", () => {
    expect(parseRangeGroups("1-2, 3", 4)).toEqual([[0, 1], [2]]);
  });
  it("describes pages compactly", () => {
    expect(describePages([0, 1, 2, 4, 6, 7])).toBe("1-3, 5, 7-8");
  });
});

describe("writePageList", () => {
  it("writes lists that read back in the same order", () => {
    expect(writePageList([])).toBe("");
    expect(writePageList([4, 0, 1, 2])).toBe("5, 1-3");
    for (const list of [[2, 1, 0], [0, 0, 1], [9, 3, 4, 5, 1]]) expect(parsePageList(writePageList(list), 10)).toEqual(list);
  });
});
