import { describe, expect, it } from "vitest";
import { EDGES, facing, limit, middleOf, placesOf, project, START, type Point } from "./space";

const far = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

describe("기억의 자리", () => {
	it("낱말이 비슷한 기억끼리 가깝고, 같은 글은 늘 같은 자리다", () => {
		const texts = ["Yuna lost her red scarf at the bookstore", "The red scarf is Yuna's, found near the bookstore", "Minji sails to the island on Friday", "Friday's ferry to the island leaves with Minji"];
		const [a, b, c, d] = placesOf(texts);
		expect(far(a, b)).toBeLessThan(far(a, c));
		expect(far(c, d)).toBeLessThan(far(b, d));
		expect(placesOf(texts)).toEqual([a, b, c, d]);
		for (const x of [a, b, c, d].flat()) expect(Math.abs(x)).toBeLessThanOrEqual(1);
	});
	it("하나뿐이거나 똑같거나 빈 글이어도 자리가 있다", () => {
		expect(placesOf([])).toEqual([]);
		expect(placesOf(["하나"])).toEqual([[0, 0, 0]]);
		for (const point of placesOf(["같은 말", "같은 말", ""])) expect(point.every(Number.isFinite)).toBe(true);
		expect(middleOf([])).toEqual([0, 0, 0]);
	});
	it("고른 점은 앞으로 오고, 뒤집히지 않는다", () => {
		const point: Point = [0.8, 0.2, -0.5];
		expect(project(point, facing(point, START), 400, 400).near).toBeGreaterThan(project(point, START, 400, 400).near);
		expect(limit({ ...START, pitch: 9, zoom: 99 })).toMatchObject({ pitch: 1.4, zoom: 5 });
		expect(EDGES).toHaveLength(12);
	});
});
