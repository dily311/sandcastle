// 화면마다 줄이 맞는지 진짜 브라우저로 재요: pnpm check:layout
// src/dev/layout.html이 견본으로 모든 화면과 옆 패널을 돌고, src/dev/layoutAudit.ts가 끝선을 재요.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "vite";

const browser = [process.env.BROWSER_PATH, "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Google/Chrome/Application/chrome.exe", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(path => path && existsSync(path));
if (!browser) throw new Error("Edge나 Chrome이 없어요. BROWSER_PATH로 알려 주세요.");
const LIMIT = 90_000;
const words = { left: "왼쪽 끝이", right: "오른쪽 끝이", middle: "가운데가", overflow: "옆으로 넘친 것이", start: "시작이", missing: "화면이 없어요", small: "200px보다 작아요" };

const waiting = new Map();
async function measure(server, width, height) {
	const profile = mkdtempSync(join(tmpdir(), "layout-"));
	const said = new Promise((done, fail) => {
		waiting.set(String(width), done);
		setTimeout(() => fail(new Error("시간 안에 끝나지 않았어요")), LIMIT).unref();
	});
	const page = spawn(browser, ["--headless=new", "--disable-gpu", "--no-first-run", `--user-data-dir=${profile}`, `--window-size=${width},${height}`, `http://localhost:${server.config.server.port}/src/dev/layout.html?report=${width}`], { stdio: "ignore" });
	try {
		return await said;
	} finally {
		page.kill();
		await new Promise(done => (page.exitCode === null ? page.once("exit", done) : done()));
		rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
	}
}
const server = await createServer({
	server: { port: 1439, strictPort: true },
	logLevel: "error",
	plugins: [
		{
			name: "layout-report",
			configureServer: ({ middlewares }) =>
				void middlewares.use("/layout-report", (request, response) => {
					let body = "";
					request.on("data", piece => (body += piece));
					request.on("end", () => (response.end(), waiting.get(request.url.slice(1))?.(JSON.parse(body))));
				}),
		},
	],
});
await server.listen();
let wrong = 0;
try {
	const windows = [["넓은 창", 1280, 900], ["좁은 창", 500, 900]];
	const said = await Promise.all(windows.map(([, width, height]) => measure(server, width, height)));
	for (const [i, { findings, starts, error }] of said.entries()) {
		const name = windows[i][0];
		if (error) throw new Error(error);
		for (const { where, what, by, detail } of findings) console.log(`${name} · ${where}: ${words[what]} ${by}px 어긋남  ${detail}`);
		wrong += findings.length;
		console.log(`${name}: 화면 ${Object.keys(starts).length}개, 어긋난 곳 ${findings.length}개`);
	}
} finally {
	await server.close();
}
process.exit(wrong ? 1 : 0);
