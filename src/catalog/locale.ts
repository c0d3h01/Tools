import messages from "./es.json";
import type { Group, Tool } from "./types";

export const languages = ["en", "es"] as const;
export const paths = () => [undefined, ...languages].map(lang => ({params: {lang}}));

export function locale(path: string) {
  const prefix = path.match(/^\/(en|es)(?=\/|$)/)?.[0] ?? "";
  const es = prefix === "/es";
  const t = (key: string) => es ? (messages as Record<string,string>)[key] ?? key : key;
  function localize<T extends Tool | Group>(item: T): T {
    if (!es) return item;
    // Only translate visible copy. IDs, file filters and option values are stable.
    return JSON.parse(JSON.stringify(item, (key, value) => {
      if (key === "tips" || key === "outputs") return value.map(t);
      return typeof value === "string" && /^(name|short|label|tagline|description|how|notes|blurb|help|hint|placeholder)$/.test(key) ? t(value) : value;
    }));
  }
  return {prefix, es, t, localize, route: path.slice(prefix.length) || "/"};
}
