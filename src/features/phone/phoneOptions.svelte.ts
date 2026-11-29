// 폰 옵션 (ADR-038 ②): 선톡·답장 반응·백그라운드. 설정 > 폰에서 고치고, 화면은 여기서 읽는다
import { pluginSetting } from "$shared/stores/aiTools.svelte";

/** 처음 쓰는 화면의 onMount에서 부른다 (아직 못 불러왔으면 불러옴) */
export function ensurePhoneOptions() {
	if (!pluginSetting.value) void pluginSetting.load();
}

export const phoneOptions = {
	get replyLife() {
		return !!pluginSetting.value?.phone?.replyLife;
	},
	get proactive() {
		return !!pluginSetting.value?.phone?.proactive;
	},
	get background() {
		return !!pluginSetting.value?.phone?.proactiveBackground;
	},
};
