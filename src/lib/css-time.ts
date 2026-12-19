// CSS time tokens may be minified from ms to s; Web Animations expects ms.
export function cssTimeToMs(value: string): number {
  const time = value.trim().toLowerCase();
  return parseFloat(time) * (time.endsWith("ms") ? 1 : 1000);
}
