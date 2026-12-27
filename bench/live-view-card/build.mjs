import { build } from 'esbuild'; import fs from 'node:fs';
fs.writeFileSync('loop.b64', fs.readFileSync('loop.h264').toString('base64'));
const v = await build({ entryPoints: ['view.ts'], bundle: true, minify: true, format: 'esm', write: false, target: 'es2022' });
fs.writeFileSync('view.html', fs.readFileSync('view.src.html', 'utf8').replace('/*JS*/', () => v.outputFiles[0].text.replaceAll('</script', '<\\/script')));
await build({ entryPoints: ['server.mjs'], bundle: true, platform: 'node', format: 'esm', outfile: 'dist/server.mjs', loader: { '.html': 'text', '.b64': 'text' }, banner: { js: "import{createRequire}from'node:module';const require=createRequire(import.meta.url);" } });
await build({ entryPoints: ['host.ts'], bundle: true, format: 'esm', outfile: 'dist/host.js' });
await build({ entryPoints: ['worker.mjs'], bundle: true, format: 'esm', outfile: 'dist/worker.js', loader: { '.html': 'text', '.b64': 'text' }, external: ['node:*'] });
