// The version lives in package.json. Without arguments this checks that Cargo agrees.
//   node scripts/version.mjs            check
//   node scripts/version.mjs 3.0.0      set
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("..", import.meta.url);
const pattern = /^(version = ")([^"]+)(")/m;
const read = path => readFileSync(new URL(path, root), "utf8");
const wanted = process.argv[2];

if (wanted) {
	if (!/^\d+\.\d+\.\d+(-[0-9a-z.]+)?$/.test(wanted)) throw new Error(`Not a version: ${wanted}`);
	writeFileSync(new URL("package.json", root), read("package.json").replace(/("version": ")[^"]+/, `$1${wanted}`));
	writeFileSync(new URL("src-tauri/Cargo.toml", root), read("src-tauri/Cargo.toml").replace(pattern, `$1${wanted}$3`));
}
const app = JSON.parse(read("package.json")).version;
const crate = read("src-tauri/Cargo.toml").match(pattern)?.[2];
if (app !== crate) {
	console.error(`package.json is ${app} but src-tauri/Cargo.toml is ${crate}. Run: node scripts/version.mjs ${app}`);
	process.exit(1);
}
console.log(app);
