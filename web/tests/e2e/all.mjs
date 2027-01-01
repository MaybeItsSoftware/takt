// Every browser test, one after another; stops at the first that fails.
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';

const here = new URL('.', import.meta.url).pathname;
const helpers = ['all.mjs', 'harness.mjs'];
for (const file of readdirSync(here).sort()) {
  if (!file.endsWith('.mjs') || helpers.includes(file)) continue;
  console.log(`\n${file}`);
  const { status } = spawnSync(process.execPath, [here + file], { stdio: 'inherit' });
  if (status !== 0) process.exit(status ?? 1);
}
