---
name: book-deconstructor
description: Four-dimensional literary reference deconstruction workflow extracting Golden 3 Chapters hooks, chapter emotion curves (-9 to +9), cross-chapter foreshadowing chains, and reusable style/craft cards isolated from target book canon.
---

# 四维拆书与可复用技法提取工艺（Book Deconstructor）

将用户主动导入的参考作品（TXT / MD / EPUB）拆解为可检索、可跨书复用的结构技法与语感切片，存入 `/data/reference_library/{ref_id}/`。

## 严格隔离边界

- 拆书产物仅表达**结构技法、节奏模式与表达特征**，存入独立 `reference_library`，绝不写入任何目标书的 `events.jsonl` 或 `canon/`。
- 提取时抽象掉专有名词与具体设定，仅保留可迁移的机制模型与简短结构例证。

## 维度一：开篇与黄金三章拆解

分析前 3 章（或短篇前 15% 篇幅）如何建立追读动力：

1. **首屏抓手（前 500 字）**：处境反差、利益锚点、第一句切入方式。
2. **信息差设计**：作者如何控制已知与未知的比例，避免开篇设定轰炸。
3. **期待感立约**：明确标出作品对读者许下的核心 Promise 与第一次微型兑现节点。

## 维度二：剧情线与情绪曲线（`-9 ~ +9`）

按章或按节提取节奏骨架：

- 为每个单元打上情绪坐标（`-9` 绝境压迫 → `0` 平缓蓄势 → `+9` 极致释放），标注核心冲突、场景结果（`yes_but` / `no_and` / `no_but` / `yes_and`）及反转密度。
- 识别作者如何在高潮前制造蓄力低谷，以及如何防止读者审美疲劳。

## 维度三：跨章伏笔链地图

追踪关键线索的三段生命周期：

- **`plant`（埋设）**：以何种日常或次要动作自然藏匿线索。
- **`advance / misdirect`（推进与误导）**：中间如何轻量回响或制造合理误判。
- **`payoff`（回收）**：回收时机、与主冲突的咬合方式、产生的认知翻转。

## 维度四：文风指纹与技法卡片

产出可被 `pack_context` 通过 FTS5 按场景精准召回的原子切片（`chunks.jsonl`）：

1. **文风统计指纹**：平均句长与离散度、对话占比、感官描写密度、段落长短分布。
2. **可学之处（Transferable Craft）**：清晰描述适用场景、操作步骤与结构模板。
3. **迁移踩坑边界（Transfer Caveats）**：标明该技法依赖的前提条件（如平台阅读习惯、题材节奏或视角限制），提醒换题材使用时如何调整。
