<script lang="ts">
	import PhonePage from "$features/phone/PhonePage.svelte";
	import { nav } from "$app/nav.svelte";

	const route = $derived(nav.current);
	const app = $derived(route.page === "phone" ? route.app : undefined);
	const convId = $derived(route.page === "phone" ? route.convId : undefined);
</script>

<PhonePage {app} {convId} windowed />
