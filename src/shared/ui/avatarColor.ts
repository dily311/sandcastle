export function avatarColor(name: string, color?: string | null): string {
	if (color) return color;
	const hue = [...name].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 17);
	return `oklch(0.72 0.09 ${hue})`;
}
