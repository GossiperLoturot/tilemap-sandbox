# native-main Godot API

ゲームは Engine シングルトン `Context` から利用する。各機能への読み取り専用プロパティは再初期化後も利用できる。取得したデータは取得時点の値として扱い、ワールドを開き直したら取り直す。

```gdscript
var result := Context.open(get_viewport())
if result.success:
    result = Context.player.spawn()
if not result.success:
    push_error(result.message)
```

毎フレーム `Context.process(delta)`、`Context.world.generate(rect)`、`Context.renderer.draw(rect)` の順に呼び出す。終了時に `Context.close()` を呼ぶ。再度 open すると現在のワールドは破棄される。

## 共通仕様

- `get_*`、`inspect`、`can_*` は状態やイベントを消費しない。単一オブジェクトが存在しない場合は null、一覧は空、数量は 0、バージョンは -1。プレイヤー不在時の位置は原点なので exists() で確認する。
- 操作結果は success、error_code、message を持つ。失敗理由の表示には message を使用する。移動は在庫と容量の範囲で部分成功し、transferred_amount が実移動量となる。ライン ID は成功時のみ有効。
- ワールドを開くと共有在庫 Global[0] が作成される。初期アイテムは一度だけ登録され、プレイヤーの有無にかかわらず参照できる。設備との入出庫や製造もこの在庫を使用する。
- ワールド座標からセルへの変換は floor。cell_to_world はセルの最小座標。接続経路は直交するセル列、表示経路は各セルの中心を通る。
- クラフトは同期処理。成功時は共有在庫をその場で更新し、バージョンを1回進める。失敗時は在庫もバージョンも変化しない。
- シグナルは状態更新後に通知する。在庫変更は process ごとにバージョンの差分をまとめて通知する。
- 個別の型は読み取り専用。配列やマップは呼び出し側で書き換えない。

## メソッドとシグナル

### Context

```gdscript
signal opened()
signal closed()
is_open() -> bool
get_tick() -> int
close() -> void
open(viewport: Viewport) -> ActionResult
process(delta_secs: float) -> void
```

### Context.world (WorldAPI)

```gdscript
generate(world_rect: Rect2) -> void
world_to_cell(world_position: Vector2) -> Vector2i
cell_to_world(cell: Vector2i) -> Vector2
get_cell_center(cell: Vector2i) -> Vector2
```

### Context.player (PlayerAPI)

```gdscript
spawn() -> ActionResult
exists() -> bool
get_position() -> Vector2
queue_movement(direction: Vector2) -> void
```

### Context.catalog (CatalogAPI)

```gdscript
get_item(item_id: int) -> ItemInfo
get_items() -> Array[ItemInfo]
get_block(block_type_id: int) -> BlockInfo
get_blocks() -> Array[BlockInfo]
get_recipe(recipe_id: int) -> RecipeInfo
get_recipes() -> Array[RecipeInfo]
```

### Context.inventory (InventoryAPI)

`item_collected` はフィールド上のドロップを共有在庫に回収した際、実際に回収できた数量を次の `Context.process()` の通知時に送る。設備からの直接移動や製造による入庫は対象外。

```gdscript
signal global_changed(version: int)
signal item_collected(item_id: int, amount: int)
get_global_stack_limit() -> int
get_global_items() -> Array[ItemStack]
get_global_version() -> int
get_global_amount(item_id: int) -> int
deposit_to_equipment(cell: Vector2i, slot_id: int, item_id: int, amount: int) -> TransferResult
withdraw_from_equipment(cell: Vector2i, slot_id: int, item_id: int, amount: int) -> TransferResult
```

### Context.selection (SelectionAPI)

```gdscript
inspect(mode: int, world_position: Vector2) -> SelectionInfo
can_harvest(mode: int, world_position: Vector2) -> bool
harvest(mode: int, world_position: Vector2) -> ActionResult
```

### Context.equipment (EquipmentAPI)

```gdscript
get_all() -> Array[EquipmentState]
exists_at(cell: Vector2i) -> bool
get_info(cell: Vector2i) -> EquipmentInfo
can_place(block_type_id: int, cell: Vector2i) -> bool
place(block_type_id: int, cell: Vector2i) -> ActionResult
remove(cell: Vector2i) -> ActionResult
set_enabled(cell: Vector2i, enabled: bool) -> ActionResult
```

### Context.logistics (LogisticsAPI)

```gdscript
can_connect(path: Array[Vector2i]) -> bool
connect_line(path: Array[Vector2i]) -> LineResult
remove_line(line_id: int) -> ActionResult
get_line(line_id: int) -> LineInfo
get_lines() -> Array[LineInfo]
```

### Context.crafting (CraftingAPI)

共有在庫を優先し、不足した中間素材をレシピの登録順で再帰的に作る。必要な設備は稼働許可済みで加工や排出待ちがないこと。1台を複数工程で使える。設備が必要な工程のスコアは半分に切り上げ、全工程の合計を上限と比較する。ticks は設備の自動加工にのみ使用する。

自動納入経路が稼働している完成品は手動クラフト不可。自動納入対象の材料が足りない場合は即座に失敗する。失敗時のプレビューは確定済みの情報のみを含む。無効な ID や未初期化時の get_preview は null。成功時の required_items と outputs は実際の在庫の純減・純増を示す。

```gdscript
can_craft(recipe_id: int) -> bool
craft(recipe_id: int) -> ActionResult
get_preview(recipe_id: int) -> CraftPreview
```

### Context.renderer (RendererAPI)

```gdscript
draw(world_rect: Rect2) -> void
```

### PanicHook

静的メソッド `PanicHook.open()` と `PanicHook.close()` で Rust のパニック通知を設定・解除する。

## 公開型

```text
ActionResult  success: bool, error_code: int, message: String
TransferResult  success: bool, error_code: int, message: String, transferred_amount: int
LineResult  success: bool, error_code: int, message: String, line_id: int
ItemInfo  item_id: int, title: String, image: String, description: String
BlockInfo  block_type_id: int, item_id: int, title: String, footprint: Vector2i, role: String, belt: bool, input: bool, output: bool
RecipeInfo  recipe_id: int, inputs: Array[ItemStack], outputs: Array[ItemStack], ticks: int, machine: int, craft_score: int
ItemStack  item_id: int, amount: int
SelectionInfo  title: String, rect: Rect2, harvestable: bool
EquipmentInfo  block_type_id: int, cell: Vector2i, enabled: bool, status: String, elapsed: int, ticks: int, slots: Dictionary
LineInfo  line_id: int, path: PackedVector2Array, progress: float, blocked: bool
CraftPreview  recipe_id: int, can_craft: bool, error_code: int, message: String, score: int, score_limit: int, required_items: Array[ItemStack], required_machines: PackedInt32Array, outputs: Array[ItemStack]
EquipmentState  cell: Vector2i, block_type_id: int, status: String
```

## 定数

### ErrorCode

- `OK = 0`
- `NOT_INITIALIZED = 1`
- `INVALID_ARGUMENT = 2`
- `NOT_FOUND = 3`
- `ALREADY_EXISTS = 4`
- `INSUFFICIENT_ITEMS = 5`
- `INVENTORY_FULL = 6`
- `PLACEMENT_BLOCKED = 7`
- `INVALID_CONNECTION = 8`
- `INVALID_OPERATION = 9`
- `CONTENT_ERROR = 10`
- `INTERNAL_ERROR = 11`
- `MACHINE_UNAVAILABLE = 12`
- `CRAFT_SCORE_EXCEEDED = 13`
- `AUTO_SUPPLIED = 14`
- `CYCLIC_RECIPE = 15`

### SelectionMode

- `NONE = 0`
- `TILE = 1`
- `BLOCK = 2`
- `ENTITY = 3`
- `COUNT = 4`

### InventorySlot

- `INPUT = 0`
- `PROCESSING = 1`
- `OUTPUT = 2`
- `COUNT = 3`

## テスト

`cargo build -p native-main` の後、プロジェクト直下で `godot --headless --script res://api_test.gd --quit-after 30` を実行する。SCRIPT ERROR がなく API PASS が表示されることを確認する。