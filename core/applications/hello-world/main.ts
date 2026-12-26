import { Polaris, Tesseract } from '@clover/tesseract';

async function main() {
  const app = await new Tesseract().connect();
  let count = 0;

  const render = async () => {
    await app.ui(
      Polaris.column('root', [
        Polaris.statusBadge('badge', `Connected: ${app.credentials.app_id}`, 'ok'),
        Polaris.text('greeting', `Hello, Clover! Taps: ${count}`, { size: 14 }),
        Polaris.button('btn-tap', 'Say Hello', async () => {
          count += 1;
          await render();
        }),
      ], 6),
    );
  };

  await render();
  // Keep container alive while Polaris event loop services button taps.
  await new Promise(() => {});
}

main().catch((err) => {
  console.error('Hello World failed:', err);
  process.exit(1);
});
