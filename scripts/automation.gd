extends Control

@onready var field = $Field
@onready var equipment_panel = $Equipment
@onready var player_inventory = $Player
@onready var hotbar := $Hotbar/Buttons
var catalog: Dictionary
var equipment_ids: Array
var equipment_buttons: Dictionary
var equipment_labels: Dictionary
var inventory_version := -1
var global_items: Array = []
var terminal = PanelContainer.new()
var rows = VBoxContainer.new()
var tabs = TabBar.new()
var feedback = Label.new()
var names: Dictionary
var previews := {}
var update_at := 0
var stock_labels := {}
var terminal_rows := {}
var selected_cell: Variant = null

var controls
var cargo_panel
var cargo_owner
var bag

func _ready():
	bag = Context.inventory.get_global()
	cargo_panel = preload("res://scenes/inventory.tscn").instantiate()
	add_child(cargo_panel)
	cargo_panel.position = Vector2(530,80)
	cargo_panel.get_node("Body/Header/Title").text = "車両収納"
	cargo_panel.hide()
	for entry in Context.catalog.get_blocks():
		catalog[entry.block_type_id] = entry
	equipment_ids = catalog.keys()
	var icons = {}
	var items = {}
	for item in Context.catalog.get_items():
		items[item.item_id] = item
	names = items
	make_terminal()
	hotbar.get_node("Inventory").text = "E  拠点管理"
	hotbar.move_child(hotbar.get_node("Inventory"),0)
	for id in items:
		var entry = items[id]
		var icon = load(entry.image)
		if icon is Image:
			icon = ImageTexture.create_from_image(icon)
		previews[id] = icon
		icons[id] = [icon, entry.title + "\n" + entry.description]
	for window in [player_inventory, equipment_panel, cargo_panel]:
		window.set_icons(icons)
	for i in equipment_ids.size():
		var id = equipment_ids[i]
		var info = catalog[id]
		var button := Button.new()
		button.focus_mode = Control.FOCUS_NONE
		var shortcut := "%d   " % (i + 1) if i < 4 else ""
		equipment_labels[id] = shortcut + info.title
		button.pressed.connect(select_mode.bind(SelectionMode.NONE, id))
		hotbar.add_child(button)
		hotbar.move_child(button, i+1)
		equipment_buttons[id] = button
	for i in SelectionMode.COUNT:
		$Modes.get_child(i).pressed.connect(select_mode.bind(i))
	hotbar.get_node("Inventory").pressed.connect(toggle_inventory)
	for window in [player_inventory, equipment_panel, cargo_panel]:
		window.closed.connect(select_mode.bind(SelectionMode.NONE))
		window.transfer.connect(move_stack.bind(window == player_inventory))
	equipment_panel.enabled_changed.connect(set_equipment_enabled)
	equipment_panel.dismantle.connect(dismantle)
	field.notice.connect(_on_field_notice)
	field.equipment.connect(open_equipment)
	$Refresh.timeout.connect(refresh)
	controls = preload("res://scripts/action_input.gd").new()
	add_child(controls)
	hotbar.get_node("Inventory").text = controls.shortcut("inventory") + "拠点管理"
	for i in mini(4,equipment_ids.size()):
		var id = equipment_ids[i]
		equipment_labels[id] = controls.shortcut(str(i+1)) + catalog[id].title
	select_mode(SelectionMode.NONE)
	refresh()
	$Refresh.start()

func show_message(text):
	$Message.text = text

func select_mode(mode, kind = -1):
	terminal.hide()
	cargo_owner = null
	controls.reset()
	var belt = catalog.has(kind) and catalog[kind].belt
	field.select_mode(mode, kind, catalog[kind].footprint if catalog.has(kind) else Vector2i.ONE, belt)
	selected_cell = null
	for window in [player_inventory, equipment_panel, cargo_panel]:
		window.hide()
	for i in SelectionMode.COUNT:
		$Modes.get_child(i).modulate = Color.AQUAMARINE if mode == i and kind < 0 else Color.WHITE
	for id in equipment_buttons:
		equipment_buttons[id].modulate = Color.AQUAMARINE if kind == id else Color.WHITE
	var hint = "左クリックで配置   /   右クリックで解除" if kind >= 0 else ""
	show_message("送り元 → 曲がり点 → 送り先   /   Esc で中止" if belt else hint)

func open_cargo(target):
	select_mode(SelectionMode.NONE)
	cargo_owner = target
	player_inventory.get_node("Body/Header/Title").text = "拠点在庫"
	player_inventory.show()
	cargo_panel.show()
	refresh()

func handle_shortcut(event):
	if event.is_action_pressed("play_inventory") or event.is_action_pressed("play_inventory_alt"):
		toggle_inventory()
	elif event.is_action_pressed("play_cancel"):
		select_mode(SelectionMode.NONE)
	elif event.is_action_pressed("play_clear"):
		if not field.points.is_empty():
			field.points.pop_back()
		else:
			select_mode(SelectionMode.NONE)
	else:
		for index in mini(4,equipment_ids.size()):
			if event.is_action_pressed("play_" + str(index+1)) and not equipment_buttons[equipment_ids[index]].disabled:
				select_mode(SelectionMode.NONE, equipment_ids[index])
				return

func toggle_inventory():
	var closing = terminal.visible
	select_mode(SelectionMode.NONE)
	if not closing:
		terminal.show()
		feedback.text = ""
		fill_terminal()

func open_equipment(cell):
	select_mode(SelectionMode.NONE)
	selected_cell = cell
	player_inventory.get_node("Body/Header/Title").text = "拠点在庫"
	player_inventory.show()
	equipment_panel.show()
	refresh()

func move_stack(slot, item_id, deposit):
	var amount = 2147483647 if Input.is_key_pressed(KEY_SHIFT) else 1
	var owner = cargo_owner if cargo_panel.visible else Context.interaction.block(selected_cell)
	if owner == null:
		return
	var other = Context.inventory.get_target(owner, InventorySlot.CARGO if cargo_panel.visible else slot)
	if other == null:
		return
	var result = Context.inventory.transfer(bag if deposit else other, other if deposit else bag, item_id, amount)
	show_message(result.message)
	refresh()

func set_equipment_enabled(enabled):
	var target = Context.interaction.block(selected_cell)
	var data = Context.equipment.get_info(selected_cell)
	if target != null and data != null and data.enabled != enabled:
		var action := &"activate" if enabled else &"deactivate"
		show_message(Context.interaction.execute(target, action, null).message)
	refresh()

func dismantle():
	var target = Context.interaction.block(selected_cell)
	if target == null:
		refresh()
		return
	var error = Context.interaction.execute(target, &"remove", null)
	if error.success:
		field.effect("send",selected_cell,"解体回収")
		select_mode(SelectionMode.NONE)
	show_message(error.message)
	refresh()

func _on_field_notice(text: String):
	show_message(text)
	refresh()

func refresh():
	if terminal.visible and tabs.current_tab in [1,2] and Time.get_ticks_msec() >= update_at:
		update_at = Time.get_ticks_msec() + 250
		if tabs.current_tab == 1:
			for recipe in Context.catalog.get_recipes():
				if terminal_rows.has(recipe.recipe_id):
					update_craft_button(terminal_rows[recipe.recipe_id], recipe)
		if tabs.current_tab == 2:
			for edge in Context.logistics.get_lines():
				if terminal_rows.has(edge.line_id):
					terminal_rows[edge.line_id].text = edge_text(edge)
			for node in Context.equipment.get_all():
				if terminal_rows.has(node.cell):
					terminal_rows[node.cell].text = node_text(node)
	var version := Context.inventory.get_version(bag)
	if version != inventory_version:
		inventory_version = version
		global_items = Context.inventory.get_items(bag)
		var amounts := {}
		for item in global_items:
			amounts[item.item_id] = item.amount
		if terminal.visible and tabs.current_tab == 0:
			for k in stock_labels:
				stock_labels[k].text = "  %s   ×%d" % [names[k].title,amounts.get(k,0)]
		for id in equipment_buttons:
			var amount: int = amounts.get(catalog[id].item_id, 0)
			var button: Button = equipment_buttons[id]
			button.text = " %s ×%d " % [equipment_labels[id], amount]
			button.disabled = amount == 0
	if field.kind >= 0 and equipment_buttons[field.kind].disabled:
		select_mode(SelectionMode.NONE)
	if not player_inventory.visible and not equipment_panel.visible:
		return
	if cargo_panel.visible:
		var target = Context.inventory.get_target(cargo_owner, InventorySlot.CARGO)
		if target == null or not Context.interaction.preview(cargo_owner, &"cargo", null).success:
			select_mode(SelectionMode.NONE)
			return
		cargo_panel.display(Context.inventory.get_items(target))
		player_inventory.display(global_items)
		return
	var allow_deposit = false
	if equipment_panel.visible:
		var data = Context.equipment.get_info(selected_cell)
		if data == null:
			select_mode(SelectionMode.NONE)
			return
		equipment_panel.equipment(catalog[data.block_type_id].title,data)
		allow_deposit = catalog[data.block_type_id].role != "inlet" and data.slots.has(InventorySlot.INPUT)
	player_inventory.display(global_items, not allow_deposit)

func action(parent, text, callback):
	var b = Button.new()
	b.text = text
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(callback)
	parent.add_child(b)
	return b

func label(parent, value):
	var l = Label.new()
	l.text = value
	parent.add_child(l)
	l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return l

func make_terminal():
	add_child(terminal)
	terminal.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	terminal.anchor_left = 0.13
	terminal.anchor_top = 0.12
	terminal.anchor_right = 0.87
	terminal.anchor_bottom = 0.85
	var body = VBoxContainer.new()
	terminal.add_child(body)
	var head = HBoxContainer.new()
	body.add_child(head)
	label(head,"  拠点管理端末").add_theme_font_size_override("font_size",22)
	action(head,"更新",fill_terminal)
	action(head,"閉じる  Esc",terminal.hide)
	body.add_child(tabs)
	for title in ["インベントリ","クラフト","生産管理"]:
		tabs.add_tab(title)
	tabs.tab_changed.connect(func(_i): fill_terminal())
	var scroll = ScrollContainer.new()
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	body.add_child(scroll)
	scroll.add_child(rows)
	rows.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	body.add_child(feedback)
	feedback.modulate = Color.AQUAMARINE

func row(text):
	var line = HBoxContainer.new()
	rows.add_child(line)
	label(line,"  " + text)
	return line

func done(error, success):
	feedback.text = success if error.success else error.message
	refresh()
	fill_terminal()

func amounts(items):
	var result = {}
	for item in items:
		result[item.item_id] = item.amount
	return result

func edge_text(edge):
	var state = "詰まり" if edge.blocked else ("搬送中" if edge.progress >= 0 else "待機")
	return "  配管 #%d   %s → %s   %s" % [edge.line_id,edge.path[0].floor(),edge.path[-1].floor(),state]

func node_text(node):
	return "  %s   %s   %s" % [catalog[node.block_type_id].title,node.cell,node.status]

func fill_terminal():
	terminal_rows.clear()
	stock_labels.clear()
	for child in rows.get_children():
		rows.remove_child(child)
		child.queue_free()
	var stock = amounts(Context.inventory.get_items(bag))
	match tabs.current_tab:
		0:
			row("品目ごとの上限  %d" % Context.inventory.get_stack_limit(bag))
			for k in names:
				stock_labels[k] = row("%s   ×%d" % [names[k].title,stock.get(k,0)]).get_child(0)
		1:
			for recipe in Context.catalog.get_recipes():
				var b = action(rows, "", craft.bind(recipe.recipe_id))
				terminal_rows[recipe.recipe_id] = b
				b.alignment = HORIZONTAL_ALIGNMENT_LEFT
				update_craft_button(b, recipe)
		2:
			for node in Context.equipment.get_all():
				terminal_rows[node.cell] = row(node_text(node)).get_child(0)
			for edge in Context.logistics.get_lines():
				var line = row(edge_text(edge))
				terminal_rows[edge.line_id] = line.get_child(0)
				action(line,"撤去",disconnect_line.bind(edge.line_id))

func disconnect_line(id):
	done(Context.logistics.remove_line(id),"配管を回収しました")

func stack_text(stacks):
	var parts := PackedStringArray()
	for stack in stacks:
		parts.append("%s ×%d" % [names[stack.item_id].title, stack.amount])
	return "、".join(parts)

func update_craft_button(button: Button, recipe: RecipeInfo):
	var preview := Context.crafting.preview(recipe.recipe_id)
	var machines := PackedStringArray()
	for machine_id in preview.required_machines:
		machines.append(catalog[machine_id].title)
	var inputs = preview.required_items if not preview.required_items.is_empty() else recipe.inputs
	var lines := PackedStringArray([stack_text(recipe.outputs), "材料  " + stack_text(inputs)])
	if not machines.is_empty():
		lines.append("設備  " + "、".join(machines))
	if preview.can_craft or preview.error_code == ErrorCode.CRAFT_SCORE_EXCEEDED:
		lines.append("スコア  %d / %d" % [preview.score, preview.score_limit])
	if not preview.can_craft:
		lines.append(preview.message)
	button.disabled = not preview.can_craft
	button.text = "\n".join(lines)

func craft(id):
	var result := Context.crafting.craft(id)
	if result.success:
		var outputs := Context.catalog.get_recipe(id).outputs
		field.effect("notify", Context.player.get_position(), "クラフト完了 " + stack_text(outputs))
	done(result, "クラフトしました")
