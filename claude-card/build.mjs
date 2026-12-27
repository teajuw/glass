import { build } from 'esbuild';
import fs from 'node:fs';
const js = (await build({ entryPoints: ['view.ts'], bundle: true, minify: true, format: 'esm', write: false, target: 'es2022' })).outputFiles[0].text;
fs.writeFileSync('view.html', fs.readFileSync('view.src.html', 'utf8').replace('/*JS*/', () => js.replaceAll('</script', '<\\/script')));
// Glass's own copy, for a Claude that reaches it through /mcp: it gets its address with each ticket.
fs.writeFileSync('../crates/glass-host/src/phone.html', fs.readFileSync('view.html', 'utf8').replace('__LIVE__', ''));
await build({ entryPoints: ['server.mjs'], bundle: true, platform: 'node', format: 'esm', outfile: 'dist/server.mjs', loader: { '.html': 'text' }, banner: { js: "import{createRequire}from'node:module';const require=createRequire(import.meta.url);" } });
// MAC=name fills in the setting for a copy that's already set up. This repo is public: don't commit one.
const manifest = JSON.parse(fs.readFileSync('manifest.json', 'utf8')); manifest.user_config.mac.default = process.env.MAC ?? '';
fs.writeFileSync('dist/manifest.json', JSON.stringify(manifest, null, 2));
