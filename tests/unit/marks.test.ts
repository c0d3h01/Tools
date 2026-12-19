import { describe, expect, it } from "vitest";
import { TOOLS } from "~/catalog/tools";
import { MARKS } from "~/components/marks";

describe("tool marks", () => {
  it("every tool has a mark and every mark a tool", () => {
    const ids = TOOLS.map((t) => t.id);
    expect(ids.filter((id) => !MARKS[id])).toEqual([]);
    expect(Object.keys(MARKS).filter((id) => !ids.includes(id))).toEqual([]);
  });
  it("paths are finite and stay on the 64-unit tile", () => {
    for (const [id, m] of Object.entries(MARKS)) {
      for (const d of [m.d, m.t ?? ""]) {
        expect(d, id).not.toMatch(/NaN|undefined|Infinity/);
        // Absolute coordinates follow M and L; relative h/v steps are checked by the renders.
        for (const n of d.matchAll(/[ML](-?[\d.]+) (-?[\d.]+)/g)) {
          for (const v of [Number(n[1]), Number(n[2])]) expect(v >= 0 && v <= 64, `${id}: ${n[0]}`).toBe(true);
        }
      }
    }
  });
});
