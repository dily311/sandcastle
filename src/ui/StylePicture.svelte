<script lang="ts" module>
	/** Small pictures of the shapes to choose from, of nothing but boxes and lines. */
	type Piece = [kind: 'art' | 'line' | 'mine' | 'face' | 'paper' | 'edge' | 'mine-edge' | 'warm' | 'cool' | 'room' | 'bar' | 'strong' | 'mark', x: number, y: number, width: number, height: number];
	const text = (x: number, widths: number[], y = 18, step = 11): Piece[] => widths.map((width, index) => ['line', x, y + index * step, width, 4]);
	const PICTURES: Record<string, Piece[]> = {
		novel: [['face', 12, 12, 9, 9], ['strong', 26, 14, 22, 5], ...text(26, [82, 82, 60], 27)],
		card: [['paper', 8, 8, 104, 26], ...text(16, [80, 58], 15), ['paper', 8, 40, 104, 26], ...text(16, [80, 44], 47)],
		messenger: [['face', 10, 14, 9, 9], ['paper', 23, 12, 58, 20], ...text(29, [44], 20), ['mine', 58, 40, 52, 20], ...text(64, [38], 48)],
		stage: [['art', 0, 0, 120, 72], ['paper', 26, 22, 68, 50], ...text(34, [52, 52, 38], 32)],
		script: [['strong', 10, 14, 18, 5], ...text(38, [72, 58], 14), ['strong', 10, 42, 18, 5], ...text(38, [72, 44], 42)],
		'speech-plain': text(16, [88, 70, 88], 20, 14),
		'speech-bar': [['line', 16, 20, 88, 4], ['bar', 16, 29, 1.5, 14], ['line', 23, 34, 63, 4], ['line', 16, 48, 88, 4]],
		'speech-underline': [['line', 16, 20, 88, 4], ['line', 16, 34, 70, 4], ['bar', 16, 41, 70, 1.5], ['line', 16, 48, 88, 4]],
		'speech-bold': [['line', 16, 20, 88, 4], ['strong', 16, 32, 70, 8], ['line', 16, 48, 88, 4]],
		fill: [['paper', 10, 14, 58, 18], ['mine', 52, 40, 58, 18]],
		outline: [['edge', 10, 14, 58, 18], ['mine-edge', 52, 40, 58, 18]],
		tint: [['room', 0, 0, 120, 72], ['edge', 10, 14, 58, 18], ['mine', 52, 40, 58, 18]],
		text: [['line', 10, 21, 58, 5], ['mine-edge', 52, 40, 58, 18]],
		person: [['warm', 10, 14, 58, 18], ['cool', 10, 40, 44, 18]],
	};
</script>

<script lang="ts">
	let { name }: { name: string } = $props();
</script>

<span class="sc-thumb"><svg viewBox="0 0 120 72" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
	{#each PICTURES[name] as [kind, x, y, width, height], index (index)}
		<rect class={kind} {x} {y} {width} {height} rx={kind === 'art' || kind === 'room' || kind === 'bar' ? 0 : kind === 'line' || kind === 'strong' ? 2 : 5} />
	{/each}
</svg></span>

<style>
	span {
		background-color: var(--color-main);
	}
	svg {
		display: block;
		width: 100%;
		height: 100%;
	}
	.line {
		fill: var(--color-line-strong);
	}
	.strong,
	.bar {
		fill: var(--color-text-soft);
	}
	.face,
	.art {
		fill: var(--color-line-strong);
	}
	.paper {
		fill: var(--color-sunken);
	}
	.art ~ .paper,
	.edge {
		fill: var(--color-main);
	}
	.edge {
		stroke: var(--color-line-strong);
	}
	.mine {
		fill: var(--color-accent);
	}
	.art ~ .paper ~ .mine,
	.face ~ .mine,
	.room {
		fill: var(--color-accent-soft);
	}
	.mine-edge {
		fill: var(--color-accent-soft);
		stroke: var(--color-accent-text);
	}
	.warm {
		fill: var(--color-orange-soft);
	}
	.cool {
		fill: var(--color-teal-soft);
	}
</style>
