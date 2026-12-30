import * as vscode from 'vscode';
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;

export function activate(context: vscode.ExtensionContext) {
  const cfg = vscode.workspace.getConfiguration('cloverLsp');
  const command = cfg.get<string>('serverPath') || 'clover-lsp';

  const serverOptions: ServerOptions = {
    run: { command, args: [] },
    debug: { command, args: [] },
  };

  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: 'file', pattern: '**/*.clover.json' },
    ],
    initializationOptions: {
      rootManifest: cfg.get<string>('rootManifest') || undefined,
      reposDir: cfg.get<string>('reposDir') || undefined,
      hubEndpoint: cfg.get<string>('hubEndpoint') || undefined,
      docsBaseUrl: cfg.get<string>('docsBaseUrl') || undefined,
    },
  };

  client = new LanguageClient(
    'cloverLsp',
    'Clover Manifest LSP',
    serverOptions,
    clientOptions,
  );
  client.start();
  context.subscriptions.push(client);
}

export function deactivate(): Thenable<void> | undefined {
  return client?.stop();
}
