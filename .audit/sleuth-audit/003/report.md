# Sleuth Audit — SandVis — SA-003

- 상태는 **Complete**다.
- 기준 커밋은 `36c02ed0aef718632dc411e9b05f684c167f43c5`다. 검토 범위의 소스는 해당 커밋과 일치했다. 기존 감사 기록, 개인 테스트 파일, 빌드 산출물과 의존성 내부 구현은 범위에서 제외했다.

## 요약

확인된 결함은 **Important (Should Fix) 1건**, **Minor (Nice to Have) 1건**이다. 가장 영향이 큰 결함은 CLI가 `--overwrite`로 악보나 설정 원본을 덮어쓰고도 성공을 반환하는 것이다. 템포·Unit의 고정 색은 현재 기능 범위에 따른 동작으로 분류했다. 캐시 관련 의심 1건은 테스트한 조건에서 재현되지 않았다.

## 발견 사항

### SA-003-001 — `--overwrite`가 악보 또는 설정 원본을 덮어씀

**Important (Should Fix) · Confirmed**

입력 악보와 설정 파일에는 확장자 제약이 없다. JSON이 들어 있는 `.mp4` 파일을 입력 또는 설정으로 사용하면서 같은 경로를 출력에 지정하면, `--overwrite`가 입력을 보호하지 않고 출력 MP4로 교체한다. CLI는 렌더 전에 JSON을 읽고, 렌더러는 인코딩을 마친 임시 파일을 출력 경로로 이동한다. [CLI 입력 처리](../../../src/main.rs#L74) · [출력 파일 교체](../../../src/render.rs#L351)

별도 임시 파일로 다음 두 명령을 각각 실행했다. 두 경우 모두 종료 코드는 `0`이었고, 원본 경로의 바이트 4–7에서 MP4의 `ftyp` 시그니처를 확인했다.

```text
sandvis render source.mp4 --output source.mp4 --overwrite
sandvis render score.json --config config.mp4 --output config.mp4 --overwrite
```

### SA-003-002 — 중첩 렌더 설정이 위치 기반 배열을 허용함

**Minor (Nice to Have) · Confirmed**

README의 렌더 설정은 `islands.tempo_unit`을 이름이 있는 필드의 객체로 정의한다. CLI는 최상위 값이 객체인지 검사하지만, 그 안에서는 Serde가 `TempoUnitOptions`의 필드 순서로 배열을 해석한다. 따라서 아래처럼 잘못된 구조가 설정 오류 없이 처리된다. [README 설정 예제](../../../README.md#L30) · [CLI 객체 검사](../../../src/main.rs#L80) · [설정 구조체](../../../src/render.rs#L182)

```json
{"resolution":"1280x720","islands":{"tempo_unit":[false,true]}}
```

이 설정으로 `sandvis render score.json --config config.json --output out.mp4`를 실행해 종료 코드 `0`과 MP4 생성을 확인했다.

`serde_json`은 구조체를 읽을 때 첫 문자가 `[`이면 Serde의 `visit_seq` 경로를 호출한다. `#[derive(Deserialize)]`는 이 경로에서 요소를 필드 선언 순서대로 읽는다. `deny_unknown_fields`는 이름을 읽는 객체 경로에 적용되며, `default`는 빠진 필드를 기본값으로 채운다. 빈 악보를 의도적으로 넣어 설정 검사와 악보 검사를 구분한 결과, 최상위 배열은 설정 단계에서 거부됐고 `islands`, `title`, `tempo_unit`, `progress_bar`, `sandwich`의 유효한 위치 기반 배열은 모두 악보 검사까지 진행했다. [Serde 구조체 역직렬화](https://serde.rs/deserialize-struct.html)

## 현재 기능 범위에 따른 동작

- **SA-003-003 · 의도된 동작.** 템포·Unit의 텍스트 색은 현재 고정이며, `#f5f6f7` 배경에서 텍스트가 같은 색으로 그려진다. 사용자 확인에 따라 감사 결함 집계에서 제외했다. [텍스트 색](../../../src/render.rs#L573)

## 재현되지 않은 의심

- **SA-003-004 · Disproven.** 반복 상태가 캐시 슬롯을 모두 사용한 뒤에도, 테스트한 프레임에서 캐시를 끈 기준 출력과 픽셀이 일치했다. 워커별 슬롯 상한은 프레임 전체의 RGBA 크기를 기준으로 계산하며, 상한을 넘긴 상태는 캐시 없이 그린다. [캐시 예산](../../../src/render.rs#L419) · [캐시 유무 비교 테스트](../../../src/render.rs#L968)

## 검토 범위와 검증 한계

- 컴파일러와 Rhythm DSL의 입력 형태, 템포·Unit 상속, 반복 기본값, 트리 확장 한도와 Scene/Node ID 부여를 검토했다. 최대 크기 악보의 메모리 사용량과 처리 시간은 측정하지 않았다.
- 시간과 레이아웃의 유리수 프레임 경계, 공개 시간 조회의 반올림, 반복 시 ID 재사용, 작은 뷰포트의 좌표 경계를 검토했다.
- 렌더 옵션 역직렬화, SVG 조합과 캐시, 프레임 인코딩 및 MP4 교체와 함께 CLI 인자 우선순위와 공개 API의 기능 게이트를 검토했다.
- Windows x64에서 `cargo test --offline --locked --features render -- --include-ignored`로 44개가 통과했다. 여섯 가지 출력 프리셋과 FFmpeg 9를 사용한 실제 MP4 검증을 포함한다. `cargo test --offline --locked`는 28개, `cargo test --offline --locked --no-default-features`는 25개가 통과했다. 테스트 수에는 doctest가 포함된다.
- Linux와 macOS는 실행 환경이 없어 검증하지 않았다. 플랫폼별 파일 교체 동작과 최대 길이 악보의 렌더 안정성은 이번 검증 범위 밖이다.
