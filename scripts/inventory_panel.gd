extends PanelContainer

signal closed
signal transfer(slot: int, item: int)
signal enabled_changed(enabled: bool)
signal dismantle
var enabled := true
var current_kind := -1

func set_icons(icons: Dictionary):
	for child in $Body.get_children():
		if child is GridContainer:
			child.icons = icons

func _ready():
	$Body/Header/Close.pressed.connect(closed.emit)
	$Body/Header.gui_input.connect(drag)
	$Body/Grid0.chosen.connect(func(id): transfer.emit(0,id))
	if has_node("Body/Grid2"):
		$Body/Grid2.chosen.connect(func(id): transfer.emit(2,id))
		$Body/Actions/Toggle.pressed.connect(func(): enabled_changed.emit(not enabled))
		$Body/Actions/Remove.pressed.connect(dismantle.emit)

func drag(event):
	if event is InputEventMouseButton and event.pressed:
		move_to_front()
	if event is InputEventMouseMotion and event.button_mask & MOUSE_BUTTON_MASK_LEFT:
		position = (position + event.relative).clamp(Vector2.ZERO, (get_viewport_rect().size - size).max(Vector2.ZERO))

func display(rows: Array, locked := false):
	$Body/Grid0.display(rows,locked)

func equipment(title, data):
	enabled = data.enabled
	$Body/Header/Title.text = title + "  ·  " + data.status
	$Body/Actions/Toggle.text = "停止" if enabled else "再開"
	if current_kind != data.kind:
		current_kind = data.kind
		configure_equipment(data)
	$Body/Progress.value = data.elapsed
	for i in data.slots:
		get_node("Body/Grid%d" % i).display(data.slots[i], i == 1)

func configure_equipment(data):
	$Body/Progress.visible = data.ticks > 0
	$Body/Progress.max_value = max(1,data.ticks)
	$Body/Label0.text = "入力" if data.ticks else "保管"
	for i in 3:
		var grid = get_node("Body/Grid%d" % i)
		grid.visible = data.slots.has(i)
		get_node("Body/Label%d" % i).visible = grid.visible
	reset_size()
	position = position.clamp(Vector2.ZERO, (get_viewport_rect().size - size).max(Vector2.ZERO))
