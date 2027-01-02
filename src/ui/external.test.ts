import { describe, expect, it } from "vitest";
import { addressOf, mediaHtml, pageWith, tagOf } from "./external";

const button = (site: string, alt: string) => `${alt}|${site}`;
const off = (html: string) => pageWith(html, false, button);
const on = (html: string) => pageWith(html, true, button);

describe("바깥 미디어", () => {
	it("HTTPS만 받고, 이름과 비밀번호가 든 주소는 거절한다", () => {
		expect(addressOf("https://a.test/x.png?b=1")).toEqual({ url: "https://a.test/x.png?b=1", site: "a.test" });
		for (const bad of ["http://a.test/x", "//a.test/x", "https://me:pw@a.test/x", "https://me@a.test/x", "javascript:x", "data:text/html,x", "x.png", "https://"]) expect(addressOf(bad)).toBeNull();
		expect(["https://a.test/x.mp4?t=1", "https://a.test/x.OGG", "https://a.test/x"].map(tagOf)).toEqual(["video", "audio", "img"]);
	});

	it("끈 동안에는 어떤 주소도 페이지에 남지 않는다", () => {
		const every = [
			'<img src="https://a.test/1.png" alt="등대">',
			'<img srcset="https://a.test/1.png 1x, https://a.test/2.png 2x">',
			'<picture><source srcset="https://a.test/1.png"><img src="data:image/png;base64,AA"></picture>',
			'<video poster="https://a.test/1.png"></video>',
			'<audio autoplay><source src="https://a.test/1.mp3"></audio>',
			'<div style="background:url(https://a.test/1.png)">x</div>',
			"<style>p{background:url('https://a.test/1.png')}</style><p>x</p>",
			'<svg><image href="https://a.test/1.png"/></svg>',
			'<table background="x"><tr><td><input type="image" src="https://a.test/1.png"></td></tr></table>',
		];
		for (const html of every) {
			const page = off(html);
			expect(page.html, html).not.toMatch(/https:\/\//);
			expect(page.html, html).toContain("data-external");
			expect(page.sites).toEqual(["a.test"]);
		}
		expect(off(every[0]).html).toContain("등대|a.test");
	});

	it("켜도 HTTPS가 아닌 것과 스스로 움직이는 것은 뺀다", () => {
		expect(on('<img src="https://a.test/1.png">').html).toContain('src="https://a.test/1.png"');
		expect(on('<div style="background:url(https://a.test/1.png)">x</div>').html).toContain("https://a.test/1.png");
		expect(on('<audio autoplay src="https://a.test/1.mp3"></audio>').html).toMatch(/<audio (?!.*autoplay).*controls/);
		const bad = on('<script>x</script><link rel="dns-prefetch" href="https://a.test"><meta http-equiv="refresh" content="0;url=https://a.test"><base href="https://a.test"><iframe src="https://a.test"></iframe><img src="http://b.test/1.png"><img src="https://me:pw@c.test/1.png"><i style="background:url(http://b.test/2.png)"></i>');
		expect(bad.html).not.toMatch(/test/);
		expect(bad.sites).toEqual([]);
	});

	it("바깥 것이 없으면 그대로다", () => {
		expect(off('<body style="color:red"><style>p{color:red}</style><p>안녕</p></body>')).toEqual({ html: '<body style="color:red"><style>p{color:red}</style><p>안녕</p></body>', sites: [] });
		expect(mediaHtml("img", 'https://a.test/"><b>', '"<')).toBe('<img src="https://a.test/&quot;>&lt;b>" alt="&quot;&lt;">');
	});

	it("버튼 없이 차단 모드에서는 외부 미디어와 URL을 조용히 제거하고 내부 URL만 유지한다", () => {
		const silent = (html: string) => pageWith(html, false, button, false);
		const externalSamples = [
			'<img src="https://a.test/1.png" alt="등대">',
			'<img srcset="https://a.test/1.png 1x, https://a.test/2.png 2x">',
			'<video src="https://a.test/1.mp4" poster="https://a.test/p.png"></video>',
			'<video poster="https://a.test/1.png"></video>',
			'<audio autoplay><source src="https://a.test/1.mp3"></audio>',
			'<picture><source srcset="https://a.test/1.png"><img src="https://a.test/2.png"></picture>',
			'<div style="background:url(https://a.test/1.png)">x</div>',
			"<style>@import 'https://a.test/a.css'; p{background:url('https://a.test/1.png')}</style><p>x</p>",
			'<svg><image href="https://a.test/1.png"/><image xlink:href="https://a.test/2.png"/></svg>',
			'<a href="https://a.test/page">링크</a>',
			'<table background="https://a.test/bg.png"><tr><td><input type="image" src="https://a.test/1.png"></td></tr></table>',
		];
		for (const html of externalSamples) {
			const page = silent(html);
			expect(page.html, html).not.toMatch(/https:\/\//i);
			expect(page.html, html).not.toContain("data-external");
			expect(page.sites, html).toEqual(["a.test"]);
		}

		const kept = silent(
			'<img src="data:image/png;base64,AA">'
			+ '<img src="blob:https://app.local/1">'
			+ '<picture><source srcset="https://a.test/1.png"><img src="data:image/png;base64,BB"></picture>'
			+ '<video src="blob:https://app.local/2" poster="https://a.test/p.png"></video>'
			+ '<a href="#section">이동</a>'
			+ '<svg><use href="#icon"></use></svg>'
			+ '<div style="background:url(data:image/png;base64,CC)">ok</div>'
			+ '<style>.ok{background:url(data:image/png;base64,DD)}.bad{background:url(https://a.test/no.png)}</style>',
		);
		expect(kept.html).not.toContain("a.test");
		expect(kept.html).not.toContain("data-external");
		expect(kept.html).toContain('src="data:image/png;base64,AA"');
		expect(kept.html).toContain('src="blob:https://app.local/1"');
		expect(kept.html).toContain('src="data:image/png;base64,BB"');
		expect(kept.html).toContain('src="blob:https://app.local/2"');
		expect(kept.html).toContain('href="#section"');
		expect(kept.html).toContain('href="#icon"');
		expect(kept.html).toContain("url(data:image/png;base64,CC)");
		expect(kept.html).toContain("url(data:image/png;base64,DD)");
	});
});
