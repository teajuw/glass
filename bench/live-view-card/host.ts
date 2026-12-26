import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
import { Client } from '@modelcontextprotocol/client';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/client';
(async () => {
  const q = new URLSearchParams(location.search);
  const client = new Client({ name: 'test-host', version: '1' }); await client.connect(new StreamableHTTPClientTransport(new URL('http://localhost:8787/mcp')) as any);
  const { contents } = await client.readResource({ uri: 'ui://live-view-test/view.html' }); const c: any = contents[0];
  const f = document.createElement('iframe'); f.setAttribute('sandbox', 'allow-scripts allow-same-origin allow-forms'); f.style.cssText = 'width:100%;height:1000px;border:0';
  document.body.append(f);
  await fetch('/stash', { method: 'POST', body: c.text });
  const bridge = new AppBridge(client as any, { name: 'test-host', version: '1' }, { serverTools: {}, updateModelContext: { text: {} } } as any, { hostContext: { displayMode: 'inline', platform: 'web' } as any });
  bridge.oninitialized = async () => { const args = {}; const r = await client.callTool({ name: 'show_live_test', arguments: args }); await bridge.sendToolInput({ arguments: args }); await bridge.sendToolResult(r as any); };
  (bridge as any).onupdatemodelcontext = async (p: any) => { (window as any).ctx = p; return {}; };
  await bridge.connect(new PostMessageTransport(f.contentWindow!, f.contentWindow!));
  const conn = q.get('declare') === '0' ? '' : (c._meta.ui.csp.connectDomains ?? []).join(' ');
  f.src = 'http://127.0.0.1:8081/view?conn=' + encodeURIComponent(conn);
})();
