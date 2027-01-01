// Builds the app in mock mode and serves it from memory on a free port, which it prints for playwright.config.ts.
import { createServer } from "node:http";
import { extname } from "node:path";
import { build } from "vite";

const TYPES = { ".css": "text/css", ".html": "text/html", ".js": "text/javascript", ".ttf": "font/ttf", ".wasm": "application/wasm", ".woff2": "font/woff2" };

const { output } = await build({ mode: "mock", logLevel: "warn", build: { write: false, reportCompressedSize: false, chunkSizeWarningLimit: Infinity } });

const files = new Map(
  output.map((file) => {
    const type = TYPES[extname(file.fileName)];
    if (!type) throw new Error(`no content type for ${file.fileName}: add it to TYPES`);
    return [`/${file.fileName}`, { type, body: Buffer.from(file.type === "chunk" ? file.code : file.source) }];
  }),
);
const page = files.get("/index.html");

const server = createServer((request, response) => {
  const { pathname } = new URL(request.url, "http://localhost");
  // Every other address is a page of the app, which its router shows
  const file = files.get(pathname) ?? (extname(pathname) in TYPES ? undefined : page);
  if (!file) return void response.writeHead(404).end();
  response.writeHead(200, { "content-type": file.type, "content-length": file.body.length }).end(file.body);
});

server.listen(0, "localhost", () => console.log(`serving the app on port ${server.address().port}`));
