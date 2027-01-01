declare const __BUILT_AT__: number;

export function AboutPage() {
  return (
    <p>Takt for the web, built {new Date(__BUILT_AT__).toLocaleDateString('en-GB', { dateStyle: 'long' })}</p>
  );
}
