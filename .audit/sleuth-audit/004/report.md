# Sleuth Audit — SandVis — SA-004

- 상태는 **Complete**다.
- 기준 소스는 `0db34ab`이며, 이전 감사 커밋 `ab3c9ad` 이후의 PNG 프리뷰, 렌더 API, 시스템 글꼴, YAML, 구간 렌더링과 두 수정의 후속 경로를 우선 검토했다.
- 전체 범위는 소스, 테스트와 fixture, 패키지 설정 및 잠금 파일, 프로젝트 문서와 라이선스다. 이전 감사 기록, 개인 테스트 파일, 빌드 산출물, 원격 메타데이터와 의존성 내부 구현은 범위에서 제외했다. 의존성은 호출 경로에 필요한 계약을 확인했다.

## 요약

**Minor (Nice to Have) · Confirmed 2건**을 재현했다. 특정 악보에서 명시적 종료 시각에 시작하는 프레임이 구간 MP4에 포함되며, 양의 십진수인 일부 YAML BPM 표기가 거부된다.

## 발견 사항

### SA-004-001 — 명시적 구간 끝에 프레임이 한 장 더 포함됨

**Minor (Nice to Have) · Confirmed**

README는 명시한 `--end` 시각에 시작하는 프레임부터 제외한다고 안내한다. 그러나 렌더러는 끝을 생략한 경우에도 공개 `f64` 악보 길이를 넘긴다. 시간 계산은 `end == duration`이면 프레임 시작 시각을 비교하는 대신 전체 프레임 수를 반환한다. 정확한 악보 길이가 프레임 경계를 미세하게 초과하지만 공개 길이가 그 경계와 같은 값으로 반올림되면, 명시한 끝에 시작한 프레임도 출력한다. [CLI 구간 계약](../../../README.md#L27) · [렌더 범위 전달](../../../src/render.rs#L418) · [끝 프레임 계산](../../../src/time.rs#L78)

다음 악보를 30fps로 렌더하고 `ffprobe -count_frames`로 실제 MP4 프레임 수를 확인했다. 종료 시각 생략은 4장, `--end 0.1`은 기대값 3장 대신 4장, `--end 0.09999999999999999`는 3장이었다. 이 악보는 정확히 0.1초보다 길지만 공개 길이는 0.1초이며, 네 번째 프레임은 0.1초 시각에 시작한다.

```json
{"measures":[{"rhythm":"1","bpm":149.99999999999999999,"unit":"1/16"}]}
```

### SA-004-002 — YAML에서 일부 양의 십진수 BPM이 거부됨

**Minor (Nice to Have) · Confirmed**

YAML의 `bpm: +120.5`, `bpm: 120.`, `bpm: .5`는 따옴표 없는 양의 십진수다. YAML 역직렬화에서 숫자를 읽은 뒤, SandVis가 정확한 타이밍 계산을 위해 확보한 원문에 JSON 숫자 문법을 다시 적용해 이 표기를 거부한다. `bpm must be an unquoted decimal number` 오류는 실제 원인을 설명하지 못한다. [입력 스펙](../../../SPEC.md#L178) · [BPM 원문 검사](../../../src/compiler.rs#L380) · [YAML 1.2.2 Core Schema](https://yaml.org/spec/1.2.2/#1032-tag-resolution)

같은 YAML 악보에서 `bpm`만 바꿔 720p PNG 프리뷰를 요청했다. `120.5`와 `1.20e2`는 종료 코드 0과 PNG를 반환했다. `+120.5`, `120.`, `.5`, `0120`는 모두 종료 코드 1과 위 오류를 반환했다.

## 재현되지 않은 의심

- **SA-004-003 · Disproven.** `preview`로 입력과 동일한 `source.png` 출력을 지정하고 `--overwrite`를 사용하자 종료 코드 1을 반환하고 JSON을 보존했다. MP4의 기존 입력·설정 충돌 회귀 테스트도 통과했다. [공통 CLI 경로 검사](../../../src/main.rs#L117)
- **SA-004-004 · Disproven.** YAML 설정의 `resolution`을 두 번 적으면 YAML 파싱 단계에서 `duplicate mapping key: resolution`으로 거부됐다. 중첩 설정 객체 검사를 포함한 기존 CLI 테스트도 통과했다. [설정 파싱](../../../src/main.rs#L225)

## 검토 범위와 검증 한계

- 컴파일러에서 JSON·YAML 객체 경계, 스칼라 타입, BPM·Unit 상속, 정확한 타임라인과 Rhythm DSL 확장 제한을 확인했다. YAML 별칭과 병합, UTF-8 BOM과 CRLF, 여러 YAML 문서 거부를 임시 파일로 확인했다.
- 시간·레이아웃에서 반복 활성 ID, 공유 직사각형 경계, 시작 시각의 프레임 선택, 명시적 끝과 실제 영상 프레임 수를 대조했다.
- 렌더러에서 fframes 구간 전달, 원본 스코어 진행률, SVG 캐시, PNG·MP4 스테이징과 최종 교체를 추적했다. Windows에서 설정 글꼴을 Arial과 Courier New로 바꾸면 PNG와 MP4 모두 제목 영역의 디코딩된 픽셀이 달라졌다. 1시간 0.5초 악보는 0초 PNG 프리뷰와 0.1초 MP4 구간 모두 전체 악보 길이 한도에 걸렸고, 문서의 전체 악보 한도와 일치한다.
- CLI의 공통 설정과 형식 선택, 공개 API의 기능 게이트, Cargo 설정과 문서·라이선스 표기를 검토했다.
- Windows x64와 로컬 FFmpeg 9에서 `cargo test --offline --locked --features render -- --include-ignored` 57개, `cargo test --offline --locked` 33개, `cargo test --offline --locked --no-default-features` 29개가 통과했다. 테스트 수에는 doctest가 포함된다.
- Linux·macOS와 시스템 글꼴이 없는 환경에서는 실행하지 않았다. 최대 규모 악보의 메모리와 렌더 시간은 측정하지 않았다.
