import * as fs from 'node:fs';
import * as path from 'node:path';
import {
  Polaris,
  PolarisHandler,
  PolarisNode,
  PolarisUiEvent,
  compilePolarisTree,
} from './polaris';

export * from './polaris';

export interface AppCredentials {
  instance_id: string;
  app_id: string;
  auth_id: string;
  api_key: string;
  zenoh_endpoint: string;
  entitlements: string[];
}

export interface StoragePaths {
  dataDir: string;
  configDir: string;
  cacheDir: string;
  credentialsFile: string;
}

export interface ZenohSample {
  keyExpr: string;
  payload: string;
}

export interface NativeBinding {
  storageFromEnv(): StoragePaths;
  loadCredentialsJson(path: string): string;
  hasEntitlement(entitlements: string[], scope: string): boolean;
  connect(credentialsJson?: string): Promise<NativeAppHandle>;
}

export interface NativeAppHandle {
  credentialsJson(): string;
  storagePaths(): StoragePaths;
  publishPolarisTreeJson(widgetJson: string): Promise<void>;
  nextPolarisEventJson(): Promise<string | null>;
  zenohPut(keyExpr: string, payload: string): Promise<void>;
  zenohQuery(keyExpr: string, payload?: string, timeoutMs?: number): Promise<ZenohSample[]>;
  openZenohSubscription(keyExpr: string): Promise<number>;
  nextZenohSample(subId: number): Promise<ZenohSample | null>;
  closeZenohSubscription(subId: number): Promise<void>;
  openUrl(url: string): Promise<void>;
  registerUrlHandlers(patterns: string[]): Promise<void>;
  listModulesJson(): Promise<string>;
  getModuleJson(moduleId: string): Promise<string>;
  senseComponentJson(moduleId: string, componentId: string): Promise<string>;
  commandComponentJson(moduleId: string, componentId: string, targetJson: string): Promise<void>;
  listGesturesJson(): Promise<string>;
  activeGesturesJson(): Promise<string>;
  sendGestureUpdateJson(cmdJson: string): Promise<string>;
  listAppsJson(): Promise<string>;
  controlApp(appId: string, action: string, activity?: string): Promise<void>;
  listNodesJson(): Promise<string>;
  restartNodeJson(nodeId: string): Promise<string>;
  listThemesJson(): Promise<string>;
}

function loadNative(): NativeBinding {
  const candidates = [
    path.resolve(__dirname, '..', 'tesseract_ts.node'),
    path.resolve(__dirname, 'tesseract_ts.node'),
  ];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      // eslint-disable-next-line @typescript-eslint/no-require-imports
      return require(candidate) as NativeBinding;
    }
  }
  throw new Error(
    `Native tesseract_ts.node not found (checked ${candidates.join(', ')}). Run 'npm run build:native'.`,
  );
}

/** Per-app storage & entitlement helpers backed by `/clover/{data,config,cache}` or `CLOVER_*` env vars. */
export class TesseractStorageHelper {
  constructor(
    public readonly paths: StoragePaths,
    private readonly entitlements: string[],
  ) {}

  get dataDir(): string {
    return this.paths.dataDir;
  }
  get configDir(): string {
    return this.paths.configDir;
  }
  get cacheDir(): string {
    return this.paths.cacheDir;
  }
  get credentialsFile(): string {
    return this.paths.credentialsFile;
  }

  dataPath(rel: string): string {
    return path.join(this.paths.dataDir, rel);
  }
  configPath(rel: string): string {
    return path.join(this.paths.configDir, rel);
  }
  cachePath(rel: string): string {
    return path.join(this.paths.cacheDir, rel);
  }

  hasEntitlement(scope: string): boolean {
    return this.entitlements.some((granted) => {
      if (granted === '*' || granted === scope) return true;
      if (granted.endsWith(':*')) {
        const prefix = granted.slice(0, -2);
        return scope === prefix || scope.startsWith(`${prefix}:`);
      }
      return false;
    });
  }

  loadJson<T = unknown>(filename: string): T {
    const raw = fs.readFileSync(this.configPath(filename), 'utf8');
    return JSON.parse(raw) as T;
  }

  saveJson(filename: string, value: unknown): void {
    fs.mkdirSync(this.paths.configDir, { recursive: true });
    fs.writeFileSync(this.configPath(filename), JSON.stringify(value, null, 2));
  }
}

/** Connected Clover application instance returned by `await new Tesseract().connect()`. */
export class TesseractApp {
  public readonly credentials: AppCredentials;
  public readonly storage: TesseractStorageHelper;
  private readonly uiHandlers = new Map<string, PolarisHandler>();
  private uiLoopStarted = false;

  constructor(private readonly native: NativeAppHandle) {
    this.credentials = JSON.parse(native.credentialsJson()) as AppCredentials;
    this.storage = new TesseractStorageHelper(
      native.storagePaths(),
      this.credentials.entitlements ?? [],
    );
  }

  private get hubPrefix(): string {
    return `com/reboot-codes/clover/hub/${this.credentials.instance_id}`;
  }

  /**
   * Publishes a Polaris widget tree to SystemUI and automatically dispatches
   * button/toggle/slider/text_field events to the callbacks attached in `tree`.
   */
  async ui(tree: PolarisNode): Promise<void> {
    this.uiHandlers.clear();
    const compiled = compilePolarisTree(tree, this.uiHandlers);
    if (!this.uiLoopStarted && this.uiHandlers.size > 0) {
      this.uiLoopStarted = true;
      void this.runPolarisEventLoop();
    }
    await this.native.publishPolarisTreeJson(JSON.stringify(compiled));
  }

  private async runPolarisEventLoop(): Promise<void> {
    while (true) {
      const raw = await this.native.nextPolarisEventJson();
      if (raw === null) break;
      const evt = JSON.parse(raw) as PolarisUiEvent;
      const handler = this.uiHandlers.get(evt.node_id);
      if (handler) {
        await handler(evt);
      }
    }
  }

  readonly zenoh = {
    put: (keyExpr: string, payload: string | Record<string, unknown>) =>
      this.native.zenohPut(
        keyExpr,
        typeof payload === 'string' ? payload : JSON.stringify(payload),
      ),
    query: (keyExpr: string, payload?: string, timeoutMs?: number) =>
      this.native.zenohQuery(keyExpr, payload, timeoutMs),
    subscribe: async (
      keyExpr: string,
      handler: (sample: ZenohSample) => void | Promise<void>,
    ): Promise<() => Promise<void>> => {
      const subId = await this.native.openZenohSubscription(keyExpr);
      let active = true;
      void (async () => {
        while (active) {
          const sample = await this.native.nextZenohSample(subId);
          if (!sample) break;
          await handler(sample);
        }
      })();
      return async () => {
        active = false;
        await this.native.closeZenohSubscription(subId);
      };
    },
  };

  readonly url = {
    open: (targetUrl: string) => this.native.openUrl(targetUrl),
    register: (patterns: string[]) => this.native.registerUrlHandlers(patterns),
    onOpen: (handler: (req: { url: string; source_app_id?: string }) => void | Promise<void>) =>
      this.zenoh.subscribe(
        `${this.hubPrefix}/appdaemon/apps/${this.credentials.app_id}/open-url`,
        (sample) => handler(JSON.parse(sample.payload)),
      ),
  };

  readonly modules = {
    list: async () => JSON.parse(await this.native.listModulesJson()),
    get: async (moduleId: string) => JSON.parse(await this.native.getModuleJson(moduleId)),
    sense: async (moduleId: string, componentId: string) =>
      JSON.parse(await this.native.senseComponentJson(moduleId, componentId)),
    command: (moduleId: string, componentId: string, target: unknown) =>
      this.native.commandComponentJson(moduleId, componentId, JSON.stringify(target)),
  };

  readonly gestures = {
    list: async () => JSON.parse(await this.native.listGesturesJson()),
    active: async () => JSON.parse(await this.native.activeGesturesJson()),
    begin: async (
      name: string,
      opts?: { priority?: number; speed?: number; intensity?: number; repeat?: boolean },
    ) =>
      JSON.parse(
        await this.native.sendGestureUpdateJson(
          JSON.stringify({
            name,
            command: {
              Begin: {
                priority: opts?.priority ?? 10,
                speed: opts?.speed ?? 1.0,
                intensity: opts?.intensity ?? 1.0,
                repeat: opts?.repeat ?? false,
              },
            },
          }),
        ),
      ),
    pause: async (name: string) =>
      JSON.parse(await this.native.sendGestureUpdateJson(JSON.stringify({ name, command: 'Pause' }))),
    resume: async (name: string) =>
      JSON.parse(await this.native.sendGestureUpdateJson(JSON.stringify({ name, command: 'Resume' }))),
    end: async (name: string) =>
      JSON.parse(await this.native.sendGestureUpdateJson(JSON.stringify({ name, command: 'End' }))),
  };

  readonly manage = {
    listApps: async () => JSON.parse(await this.native.listAppsJson()),
    controlApp: (appId: string, action: string, activity?: string) =>
      this.native.controlApp(appId, action, activity),
    listNodes: async () => JSON.parse(await this.native.listNodesJson()),
    restartNode: async (nodeId = '@master') => JSON.parse(await this.native.restartNodeJson(nodeId)),
    listThemes: async () => JSON.parse(await this.native.listThemesJson()),
  };
}

/** Primary entrypoint for Clover applications in TypeScript. */
export class Tesseract {
  static storage(): TesseractStorageHelper {
    const dataDir = process.env.CLOVER_DATA_DIR ?? '/clover/data';
    const configDir = process.env.CLOVER_CONFIG_DIR ?? '/clover/config';
    const cacheDir = process.env.CLOVER_CACHE_DIR ?? '/clover/cache';
    const credentialsFile = process.env.CLOVER_CREDENTIALS_FILE ?? '/clover/credentials.json';
    let entitlements: string[] = [];
    if (fs.existsSync(credentialsFile)) {
      const parsed = JSON.parse(fs.readFileSync(credentialsFile, 'utf8')) as Partial<AppCredentials>;
      entitlements = parsed.entitlements ?? [];
    }
    return new TesseractStorageHelper({ dataDir, configDir, cacheDir, credentialsFile }, entitlements);
  }

  async connect(credentials?: AppCredentials): Promise<TesseractApp> {
    const native = loadNative();
    const handle = await native.connect(
      credentials ? JSON.stringify(credentials) : undefined,
    );
    return new TesseractApp(handle);
  }
}

export { Polaris };
