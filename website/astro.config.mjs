// @ts-check
import { defineConfig } from 'astro/config';

import path from 'node:path';
import fs from 'node:fs';

import tailwindcss from '@tailwindcss/vite';
import starlight from '@astrojs/starlight';

// Resolve the real path of public/rust (follows symlinks automatically if present)
const publicRustPath = path.resolve('./public/rust');
const rustdocDir = fs.existsSync(publicRustPath)
  ? fs.realpathSync(publicRustPath)
  : path.resolve('../target/doc');

/** @type {Record<string, string>} */
const mimeTypes = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.wasm': 'application/wasm',
};

/** @returns {import('vite').Plugin} */
function serveRustdocDev() {
  return {
    name: 'serve-rustdoc-dev',
    configureServer(server) {
      server.middlewares.use('/rust', (req, res, next) => {
        const cleanUrl = (req.url || '/').split('?')[0];
        let filePath = path.join(rustdocDir, cleanUrl);

        // Prevent directory traversal outside rustdocDir
        if (!filePath.startsWith(rustdocDir)) {
          res.statusCode = 403;
          res.end('Forbidden');
          return;
        }

        // Redirect /rustdoc/clover_hub -> /rustdoc/clover_hub/ so relative CSS/JS paths resolve
        if (fs.existsSync(filePath) && fs.statSync(filePath).isDirectory()) {
          if (!cleanUrl.endsWith('/')) {
            res.writeHead(301, { Location: `/rust${cleanUrl}/` });
            res.end();
            return;
          }
          filePath = path.join(filePath, 'index.html');
        }

        if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
          const ext = path.extname(filePath);
          res.setHeader('Content-Type', mimeTypes[ext] || 'application/octet-stream');
          fs.createReadStream(filePath).pipe(res);
          return;
        }

        next();
      });
    },
  };
}

// https://astro.build/config
export default defineConfig({
  site: 'https://clover.recorp.cc',
  vite: {
    plugins: [tailwindcss(), serveRustdocDev()],
  },

  integrations: [
    starlight({
      title: "C.L.O.V.E.R.",
      social: [
        { icon: 'forgejo', label: 'Forgejo', href: 'https://git.reboot-codes.com/Reboot-Codes/clover' },
      ],
      editLink: {
        baseUrl: 'https://git.reboot-codes.com/Reboot-Codes/clover/_edit/main/website/',
      },
      components: {
        Footer: './src/components/Footer.astro',
      },
      sidebar: [
        {
          label: "For Users",
          items: [{autogenerate: { directory: 'user' }}]
        },
        {
          label: "For Developers",
          items: [
            "developer",
            "developer/requirements",
            "developer/certification",
            {
              label: "Apps",
              items: [
                { autogenerate: { directory: "developer/apps" } },
                {
                  label: "Tesseract",
                  link: "/rust/tesseract",
                  badge: { text: 'Rustdoc', variant: 'note' },
                }
              ]
            },
            {
              label: "Gestures",
              items: [
                { autogenerate: { directory: "developer/gestures" } },
              ]
            },
            {
              label: "Modules",
              items: [
                { autogenerate: { directory: "developer/modules" } },
                {
                  label: "CarbonFiber",
                  link: "/rust/carbon_fiber",
                  badge: { text: 'Rustdoc', variant: 'note' },
                }
              ]
            },
            {
              label: "Configurators",
              items: [
                { autogenerate: { directory: "developer/configure" } },
                {
                  label: "CarbonSteel",
                  link: "/rust/carbon_steel",
                  badge: { text: 'Rustdoc', variant: 'note' },
                },
                {
                  label: "CarbonComposition",
                  link: "/rust/carbon_composition",
                  badge: { text: 'Rustdoc', variant: 'note' },
                }
              ]
            },
            {
              label: "Contribute",
              items: [
                { autogenerate: { directory: "developer/contributing" } },
                {
                  label: "CloverHub",
                  link: "/rust/clover_hub",
                  badge: { text: 'Rustdoc', variant: 'note' },
                },
                {
                  label: "CarbonComposition",
                  link: "/rust/carbon_composition",
                  badge: { text: 'Rustdoc', variant: 'note' },
                }
              ]
            },
          ]
        }
      ]
    }),
  ],
});
