/** 아바타 바탕색: 정한 색이 없으면 이름에서 정함 (같은 이름은 늘 같은 색). 그림 없는 카드 물들이기도 같은 색 (M96-5) */
export function avatarColor(name: string, color?: string | null): string {
	if (color) return color;
	const hue = [...name].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 17);
	return `oklch(0.72 0.09 ${hue})`;
}
