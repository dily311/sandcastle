<script lang="ts">
	// 메신저 창 (5-I-2, ADR-037): 폰의 대화 앱을 창 하나에 — 친구·채팅 목록, 대화방은 저마다 대화방 창으로
	import PhonePage from "$features/phone/PhonePage.svelte";
</script>

<PhonePage app="messages" messenger />
