import { describe, expect, it } from "vitest";
import { browseFolder, joinFolderPath, matchesAssetVersion, splitFolderPath } from "./assetFolders";

describe("assetFolders", () => {
	it("splits and joins folder paths cleanly", () => {
		expect(splitFolderPath("")).toEqual([]);
		expect(splitFolderPath(null)).toEqual([]);
		expect(splitFolderPath("v2/summer")).toEqual(["v2", "summer"]);
		expect(splitFolderPath(" v2 \\ summer / ")).toEqual(["v2", "summer"]);
		expect(joinFolderPath(["v2", "summer"])).toBe("v2/summer");
		expect(joinFolderPath([])).toBe("");
	});

	it("groups direct items and nested subfolders at each level", () => {
		const items = [
			{ id: "1", folder: "" },
			{ id: "2", folder: "v1" },
			{ id: "3", folder: "v2" },
			{ id: "4", folder: "v2/summer" },
			{ id: "5", folder: "v2/winter" },
		];
		const root = browseFolder(items, (x) => splitFolderPath(x.folder), []);
		expect(root.directItems.map((x) => x.id)).toEqual(["1"]);
		expect(root.subfolders.map((f) => [f.name, f.count])).toEqual([
			["v1", 1],
			["v2", 3],
		]);

		const v2 = browseFolder(items, (x) => splitFolderPath(x.folder), ["v2"]);
		expect(v2.directItems.map((x) => x.id)).toEqual(["3"]);
		expect(v2.subfolders.map((f) => [f.name, f.path, f.count])).toEqual([
			["summer", ["v2", "summer"], 1],
			["winter", ["v2", "winter"], 1],
		]);
	});

	it("matches default(root) only when version is unselected, and exact folder when selected", () => {
		expect(matchesAssetVersion("", null)).toBe(true);
		expect(matchesAssetVersion("", "")).toBe(true);
		expect(matchesAssetVersion("v1", null)).toBe(false);
		expect(matchesAssetVersion("v1", "v1")).toBe(true);
		expect(matchesAssetVersion("V1", "v1")).toBe(true);
		expect(matchesAssetVersion("", "v1")).toBe(false);
		expect(matchesAssetVersion("v2", "v1")).toBe(false);
	});
});
