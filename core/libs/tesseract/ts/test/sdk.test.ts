import { describe, expect, test } from 'bun:test';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { Polaris, PolarisHandler, Tesseract, compilePolarisTree } from '../src_ts/index';

describe('Tesseract TypeScript SDK', () => {
  test('Polaris tree compilation extracts handlers and strips _handler', () => {
    const handlers = new Map<string, PolarisHandler>();
    let pressed = false;
    const tree = Polaris.column('root', [
      Polaris.text('title', 'Hello Clover'),
      Polaris.button('btn-go', 'Go', () => {
        pressed = true;
      }),
    ]);

    const compiled = compilePolarisTree(tree, handlers);
    expect(handlers.has('btn-go')).toBe(true);
    expect(JSON.stringify(compiled)).not.toContain('_handler');

    handlers.get('btn-go')?.({
      app_id: 'com.example.app',
      node_id: 'btn-go',
      kind: 'click',
    });
    expect(pressed).toBe(true);
  });

  test('Tesseract.storage resolves CLOVER_* env vars and entitlement wildcards', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'clover-ts-'));
    const credsPath = path.join(tmp, 'credentials.json');
    fs.writeFileSync(
      credsPath,
      JSON.stringify({
        instance_id: 'inst-1',
        app_id: 'com.example.app',
        auth_id: 'app-com.example.app',
        api_key: 'secret',
        zenoh_endpoint: 'tcp/127.0.0.1:6699',
        entitlements: ['modules:sense:*', 'net:internet'],
      }),
    );
    process.env.CLOVER_DATA_DIR = path.join(tmp, 'data');
    process.env.CLOVER_CONFIG_DIR = path.join(tmp, 'config');
    process.env.CLOVER_CACHE_DIR = path.join(tmp, 'cache');
    process.env.CLOVER_CREDENTIALS_FILE = credsPath;

    const storage = Tesseract.storage();
    expect(storage.hasEntitlement('modules:sense:temp')).toBe(true);
    expect(storage.hasEntitlement('modules:command:blinkie')).toBe(false);
    storage.saveJson('prefs.json', { theme: 'recorp-mint' });
    expect(storage.loadJson<{ theme: string }>('prefs.json').theme).toBe('recorp-mint');

    fs.rmSync(tmp, { recursive: true, force: true });
  });
});
