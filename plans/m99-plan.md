# M99 Vertex Gemini 4 캐시 최소 길이 진단 수정

2026-12-12 · dev

[Google의 Gemini 4 안내](https://docs.cloud.google.com/gemini/platform/models/start/get-started-with-gemini-4)와 [캐시 제한](https://docs.cloud.google.com/gemini/platform/models/capabilities/context-caching)에 따르면 4 계열은 동일한 앞부분이 최소 4,096토큰일 때 암시적 캐시를 쓴다. 명시적 캐시는 지원하지 않는다. 앱은 2,048~4,095토큰도 가능하다고 잘못 표시했다. 전체 입력이 길어도 시각, 동적 로어북, 메모리 등이 앞에서 바뀌면 공통 구간은 짧아진다.

Vertex와 AI Studio는 본문 생성과 `usageMetadata.cachedContentTokenCount` 수집 경로를 공유한다. 4 계열만 캐시를 끄는 분기는 없었다. 네 모델의 경계값과 스트림 중간에만 오는 적중 수치를 테스트한다. 표시 기준만 바꾸고 프롬프트 순서와 과금 방식은 유지한다.

실제 요청의 원인은 미확정이다. 같은 모델·프로젝트에서 고정 지시를 앞으로 두고 짧은 간격으로 대화를 이어 가며 컨텍스트의 공통 길이 추정치와 연속 응답의 캐시 읽기 수치를 대조한다. 기준 충족만으로 적중이 보장되지는 않는다.
