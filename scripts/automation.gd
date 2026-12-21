extends Control

var camera: Camera3D
var catalog: Dictionary
var kind := -1
var selected: Variant = null
var panel := PanelContainer.new()
var columns := HBoxContainer.new()
var bar := HBoxContainer.new()
var message := Label.new()
var progress: ProgressBar
var last := []
var cooldown := 0.0
var buttons := {}

func _ready():
	set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	mouse_filter = MOUSE_FILTER_IGNORE
	catalog = Context.get_automation_catalog()
	add_child(bar)
	bar.set_anchors_and_offsets_preset(PRESET_CENTER_BOTTOM)
	bar.grow_horizontal = GROW_DIRECTION_BOTH
	bar.grow_vertical = GROW_DIRECTION_BEGIN
	bar.offset_bottom = -16
	bar.offset_top = -16
	for id in catalog:
		var entry = catalog[id]
		var title = ("→ " if entry.input else "") + entry.title + (" →" if entry.output else "")
		buttons[id] = button(bar, " %d   %s " % [buttons.size()+1, title], choose.bind(id))
	button(bar, " E   所持品 ", inventory)
	add_child(message)
	message.set_anchors_and_offsets_preset(PRESET_CENTER_TOP)
	message.grow_horizontal = GROW_DIRECTION_BOTH
	message.position.y = 16
	message.add_theme_color_override("font_outline_color", Color.BLACK)
	message.add_theme_constant_override("outline_size", 5)
	add_child(panel)
	panel.set_anchors_and_offsets_preset(PRESET_CENTER)
	panel.grow_horizontal = GROW_DIRECTION_BOTH
	panel.grow_vertical = GROW_DIRECTION_BOTH
	var margin := MarginContainer.new()
	for side in ["top","bottom","left","right"]:
		margin.add_theme_constant_override("margin_"+side, 16)
	panel.add_child(margin)
	margin.add_child(columns)
	columns.add_theme_constant_override("separation", 24)
	choose(-1)

func button(parent, title, action):
	var b := Button.new()
	b.text = title
	b.focus_mode = FOCUS_NONE
	b.pressed.connect(action)
	parent.add_child(b)
	return b

func label(parent, title):
	var l := Label.new()
	l.text = title
	parent.add_child(l)
	return l

func choose(id):
	kind = id
	selected = null
	panel.hide()
	last = []
	for key in buttons:
		buttons[key].modulate = Color("72ffca") if key == id else Color.WHITE
	message.text = "左クリックで配置   /   右クリックで解除" if id >= 0 else ""

func inventory():
	var opening := not panel.visible
	choose(-1)
	if opening:
		panel.show()
		refresh()

func cell() -> Vector2i:
	var p := camera.project_position(get_viewport().get_mouse_position(), camera.global_position.z)
	return Vector2i(Vector2(p.x,p.y).floor())

func _unhandled_input(event):
	if event is InputEventKey and event.pressed and not event.echo:
		var index = event.keycode - KEY_1
		if index >= 0 and index < catalog.size():
			choose(catalog.keys()[index])
		elif event.keycode == KEY_E:
			inventory()
		elif event.keycode == KEY_ESCAPE:
			choose(-1)
	if event is InputEventMouseButton and event.pressed:
		if event.button_index == MOUSE_BUTTON_RIGHT:
			choose(-1)
		elif event.button_index == MOUSE_BUTTON_LEFT:
			var pos := cell()
			if kind >= 0:
				message.text = Context.place_block(kind,pos)
			elif not Context.inspect_block(pos).is_empty():
				choose(-1)
				selected = pos
				panel.show()
				refresh()
			else:
				choose(-1)

func _process(delta):
	queue_redraw()
	cooldown -= delta
	if panel.visible and cooldown <= 0 and not Input.is_mouse_button_pressed(MOUSE_BUTTON_LEFT):
		refresh()

func _draw():
	if kind < 0 or get_viewport().gui_get_hovered_control():
		return
	var c := cell()
	var p := camera.unproject_position(Vector3(c.x,c.y,0))
	var q := camera.unproject_position(Vector3(c.x+1,c.y+1,0))
	var rect := Rect2(p,q-p).abs()
	var tint := Color.AQUAMARINE if Context.can_place_block(kind,c) else Color.TOMATO
	draw_rect(rect,Color(tint,0.38))
	draw_rect(rect,tint,false,2)

func move_stack(slot, key, deposit):
	var amount := 2147483647 if Input.is_key_pressed(KEY_SHIFT) else 1
	message.text = Context.transfer_item(selected,slot,key,amount,deposit)
	refresh()

func stacks(parent, rows, slot, deposit, locked):
	if rows.is_empty():
		label(parent,"—")
	for row in rows:
		var title = "%s     × %d" % [row.title,row.amount]
		if locked:
			label(parent,title)
		else:
			button(parent,title,move_stack.bind(slot,row.kind,deposit))

func column():
	var box := VBoxContainer.new()
	box.custom_minimum_size.x = 220
	columns.add_child(box)
	return box

func toggle(enabled):
	message.text = Context.set_block_enabled(selected, enabled)
	refresh()

func dismantle():
	var error = Context.remove_block(selected)
	if error.is_empty():
		choose(-1)
	message.text = error

func refresh():
	cooldown = 0.1
	var bag = Context.get_player_inventory()
	var data = {} if selected == null else Context.inspect_block(selected)
	if selected != null and data.is_empty():
		choose(-1)
		return
	var elapsed = data.get("elapsed", 0)
	data.erase("elapsed")
	if last == [bag,data]:
		if is_instance_valid(progress):
			progress.value = elapsed
		return
	progress = null
	last = [bag,data]
	for child in columns.get_children():
		columns.remove_child(child)
		child.queue_free()
	var left = column()
	label(left,"所持品")
	stacks(left,bag,0,true,data.is_empty() or not data.slots.has(0))
	label(left,"クリックで1個移動\nShift + クリックで一括移動")
	button(left,"閉じる   Esc",choose.bind(-1))
	if data.is_empty():
		return
	var right = column()
	label(right,catalog[data.kind].title + "   /   " + data.status)
	if data.ticks:
		progress = ProgressBar.new()
		progress.max_value = data.ticks
		progress.value = elapsed
		right.add_child(progress)
	for slot in data.slots:
		label(right,["入力" if data.ticks else "保管","加工中","出力"][slot])
		stacks(right,data.slots[slot],slot,false,slot == 1)
	button(right,"停止" if data.enabled else "再開",toggle.bind(not data.enabled))
	button(right,"撤去",dismantle)
