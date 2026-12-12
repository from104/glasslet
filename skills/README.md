# 에이전트 스킬

[English](README-en.md)

`glasslet/`은 AI 에이전트가 `glasslet-cli`로 Calc, Clock, Day, Todo, Memo를 다루게 하는 스킬이다. [Agent Skills](https://agentskills.io) 형식(`SKILL.md` + `references/`)이라 원본 하나를 세 도구가 그대로 읽는다.

| 도구 | 읽는 곳 |
|---|---|
| Claude Code | `~/.claude/skills/glasslet/` |
| Codex CLI | `~/.agents/skills/glasslet/` |
| Gemini CLI | `~/.agents/skills/glasslet/` (Agent Skills는 실험 기능이라 설정에서 켜야 함) |
| claude.ai, ChatGPT | zip 올리기. 단 이 둘은 사용자 컴퓨터에서 명령을 실행하지 못하므로 쓸모는 참조 정도 |

## 설치

```sh
tools/agent-skill/install.sh            # 위 두 폴더에 skills/glasslet 링크
tools/agent-skill/install.sh --remove   # 링크 제거
tools/agent-skill/install.sh --zip glasslet-skill.zip
```

링크라서 저장소를 갱신하면 스킬도 따라 바뀐다.

## 구성

- `glasslet/SKILL.md`: 손으로 쓴 부분. 바이너리 찾기, `--json`, id, 날짜, 종료 코드, 휴지통, 사용자 확인이 필요한 명령, 앱별 대표 명령. 에이전트가 읽는 글이라 영어로 쓰고 한국어 요청에도 걸리도록 `description`에 한국어 낱말을 넣었다.
- `glasslet/references/*.md`: `glasslet-cli` 도움말에서 생성. 고치지 말고 `tools/agent-skill/gen.sh`로 다시 만든다. `--check`는 비교만 한다.

설치본이 저장소보다 오래되면 명령이 빠져 있을 수 있다. 그래서 스킬은 처음 쓰는 명령마다 설치된 `--help`를 먼저 보게 한다.
