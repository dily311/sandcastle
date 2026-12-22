<script lang="ts">
	/** Drawn where a chapter has no picture of its own. */
</script>

<svg class="scene" viewBox="0 0 690 110" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
	<rect class="sky" width="690" height="110" />
	<circle class="sun" cx="523" cy="24" r="17.5" />
	<path class="far" d="M0 110V89C45 58 85 45 128 45C185 45 225 66 265 86C300 103 340 110 380 110ZM425 110C500 92 540 18 632 18C660 18 680 30 690 48V110Z" />
	<path class="near" d="M0 110V106C60 88 130 81 190 81C280 81 340 103 425 110ZM540 110C600 106 650 92 690 78V110Z" />
	<path class="wall" d="M310 58h42v28h-42z" />
	<path class="roof" d="M302 58l29-23 29 23z" />
	<path class="door" d="M326 66h11v20h-11z" />
</svg>

<style>
	svg {
		display: block;
		width: 100%;
		height: 100%;
	}
	.sky {
		fill: var(--scene-sky);
	}
	.sun {
		fill: var(--scene-sun);
	}
	.far {
		fill: var(--scene-far);
	}
	.near {
		fill: var(--scene-near);
	}
	.wall {
		fill: var(--scene-wall);
	}
	.roof {
		fill: var(--scene-roof);
	}
	.door {
		fill: var(--scene-door);
	}
</style>
