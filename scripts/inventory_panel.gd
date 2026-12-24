extends PanelContainer

signal closed
signal transfer(slot: int, item: int)
signal enabled_changed(enabled: bool)
signal dismantle
enum InventorySlot { INPUT, PROCESSING, OUTPUT }
var enabled := true
var current_kind := -1

func set_icons(icons: Dictionary):
	for container in $Body.get_children():
		if container is ScrollContainer:
			container.get_node("Grid").icons = icons

func grid(slot: int):
	return get_node("Body/Slots%d/Grid" % slot)

func _ready():
	$Body/Header/Close.pressed.connect(closed.emit)
	$Body/Header.gui_input.connect(drag)
	grid(InventorySlot.INPUT).chosen.connect(func(id): transfer.emit(InventorySlot.INPUT, id))
	if has_node("Body/Slots2"):
		grid(InventorySlot.OUTPUT).chosen.connect(func(id): transfer.emit(InventorySlot.OUTPUT, id))
		$Body/Actions/Toggle.pressed.connect(func(): enabled_changed.emit(not enabled))
		$Body/Actions/Remove.pressed.connect(dismantle.emit)

func drag(event):
	if event is InputEventMouseButton and event.pressed:
		move_to_front()
	if event is InputEventMouseMotion and event.button_mask & MOUSE_BUTTON_MASK_LEFT:
		position = (position + event.relative).clamp(Vector2.ZERO, (get_viewport_rect().size - size).max(Vector2.ZERO))

func display(rows: Array, locked := false):
	grid(InventorySlot.INPUT).display(rows,locked)

func equipment(title, data):
	enabled = data.enabled
	$Body/Header/Title.text = title + "  ·  " + data.status
	$Body/Actions/Toggle.text = "停止" if enabled else "再開"
	if current_kind != data.kind:
		current_kind = data.kind
		configure_equipment(data)
	$Body/Progress.value = data.elapsed
	for i in data.slots:
		grid(i).display(data.slots[i], i == InventorySlot.PROCESSING)

func configure_equipment(data):
	$Body/Progress.visible = data.ticks > 0
	$Body/Progress.max_value = max(1,data.ticks)
	$Body/Label0.text = "入力" if data.ticks else "保管"
	for i in InventorySlot.size():
		var container = get_node("Body/Slots%d" % i)
		container.visible = data.slots.has(i)
		get_node("Body/Label%d" % i).visible = container.visible
	reset_size()
	position = position.clamp(Vector2.ZERO, (get_viewport_rect().size - size).max(Vector2.ZERO))
