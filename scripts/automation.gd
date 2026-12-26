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
var player_items: Array = []
var terminal = PanelContainer.new()
var rows = VBoxContainer.new()
var tabs = TabBar.new()
var feedback = Label.new()
var names: Dictionary
var previews := {}
var update_at := 0
var current_order: Label
var queue_label: Label
var stock_labels := {}
var production_rows := {}
var selected_cell: Variant = null

func _ready():
	catalog = Context.get_automation_catalog()
	equipment_ids = catalog.keys()
	var icons = {}
	var items = Context.get_item_catalog()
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
	for window in [player_inventory, equipment_panel]:
		window.set_icons(icons)
	for i in equipment_ids.size():
		var id = equipment_ids[i]
		var info = catalog[id]
		var button := Button.new()
		button.focus_mode = Control.FOCUS_NONE
		var shortcut := "%d   " % (i + 1) if i < 4 else ""
		equipment_labels[id] = shortcut + info.title
		button.pressed.connect(select_mode.bind(field.Mode.NONE, id))
		hotbar.add_child(button)
		hotbar.move_child(button, i+1)
		equipment_buttons[id] = button
	for i in field.Mode.size():
		$Modes.get_child(i).pressed.connect(select_mode.bind(i))
	hotbar.get_node("Inventory").pressed.connect(toggle_inventory)
	for window in [player_inventory, equipment_panel]:
		window.closed.connect(select_mode.bind(field.Mode.NONE))
		window.transfer.connect(move_stack.bind(window == player_inventory))
	equipment_panel.enabled_changed.connect(set_equipment_enabled)
	equipment_panel.dismantle.connect(dismantle)
	field.notice.connect(_on_field_notice)
	field.equipment.connect(open_equipment)
	$Refresh.timeout.connect(refresh)
	select_mode(field.Mode.NONE)
	refresh()
	$Refresh.start()

func show_message(text):
	$Message.text = text

func select_mode(mode, kind = -1):
	terminal.hide()
	var belt = catalog.has(kind) and catalog[kind].belt
	field.select_mode(mode, kind, catalog[kind].size if catalog.has(kind) else Vector2i.ONE, belt)
	selected_cell = null
	for window in [player_inventory, equipment_panel]:
		window.hide()
	for i in field.Mode.size():
		$Modes.get_child(i).modulate = Color.AQUAMARINE if mode == i and kind < 0 else Color.WHITE
	for id in equipment_buttons:
		equipment_buttons[id].modulate = Color.AQUAMARINE if kind == id else Color.WHITE
	var hint = "左クリックで配置   /   右クリックで解除" if kind >= 0 else ""
	show_message("送り元 → 曲がり点 → 送り先   /   Esc で中止" if belt else hint)

func _unhandled_input(event):
	if event is InputEventKey and event.pressed and not event.echo:
		match event.keycode:
			KEY_1, KEY_2, KEY_3, KEY_4:
				var index: int = event.keycode - KEY_1
				if index < equipment_ids.size() and not equipment_buttons[equipment_ids[index]].disabled:
					select_mode(field.Mode.NONE, equipment_ids[index])
			KEY_E, KEY_I: toggle_inventory()
			KEY_ESCAPE: select_mode(field.Mode.NONE)
	if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_RIGHT:
		if not field.points.is_empty():
			field.points.pop_back()
		else:
			select_mode(field.Mode.NONE)

func toggle_inventory():
	var closing = terminal.visible
	select_mode(field.Mode.NONE)
	if not closing:
		terminal.show()
		feedback.text = ""
		fill_terminal()

func open_equipment(cell):
	select_mode(field.Mode.NONE)
	selected_cell = cell
	player_inventory.get_node("Body/Header/Title").text = "拠点在庫"
	player_inventory.show()
	equipment_panel.show()
	refresh()

func move_stack(slot, item_id, deposit):
	var amount = 2147483647 if Input.is_key_pressed(KEY_SHIFT) else 1
	if equipment_panel.visible:
		show_message(Context.transfer_item(selected_cell, slot, item_id, amount, deposit))
	refresh()

func set_equipment_enabled(enabled):
	show_message(Context.set_block_enabled(selected_cell, enabled))
	refresh()

func dismantle():
	var error = Context.remove_block(selected_cell)
	if error.is_empty():
		field.effect("send",selected_cell,"解体回収")
		select_mode(field.Mode.NONE)
	show_message(error)
	refresh()

func _on_field_notice(text: String):
	show_message(text)
	refresh()

func refresh():
	if terminal.visible and tabs.current_tab in [3,4] and Time.get_ticks_msec() >= update_at:
		update_at = Time.get_ticks_msec() + 250
		var data = Context.industry(true)
		if tabs.current_tab == 3 and is_instance_valid(current_order):
			queue_label.text = data.queue
			current_order.text = "  注文 %d    %s" % [data.orders,data.message]
			for recipe in data.recipes:
				if production_rows.has(recipe.id):
					var button = production_rows[recipe.id]
					button.disabled = not recipe.ok
					button.text = recipe.label
		if tabs.current_tab == 4:
			for edge in data.edges:
				if production_rows.has(edge.id):
					production_rows[edge.id].text = edge_text(edge)
			for node in data.nodes:
				if production_rows.has(node.pos):
					production_rows[node.pos].text = node_text(node)
	var version := Context.get_base_inventory_version()
	if version != inventory_version:
		inventory_version = version
		player_items = Context.get_base_inventory()
		var amounts := {}
		for item in player_items:
			amounts[item.kind] = item.amount
		if terminal.visible and tabs.current_tab == 2:
			for k in stock_labels:
				stock_labels[k].text = "  %s   ×%d" % [names[k].title,amounts.get(k,0)]
		for id in equipment_buttons:
			var amount: int = amounts.get(catalog[id].item_id, 0)
			var button: Button = equipment_buttons[id]
			button.text = " %s ×%d " % [equipment_labels[id], amount]
			button.disabled = amount == 0
	if field.kind >= 0 and equipment_buttons[field.kind].disabled:
		select_mode(field.Mode.NONE)
	if not player_inventory.visible and not equipment_panel.visible:
		return
	var allow_deposit = false
	if equipment_panel.visible:
		var data = Context.inspect_block(selected_cell)
		if data.is_empty():
			select_mode(field.Mode.NONE)
			return
		equipment_panel.equipment(catalog[data.kind].title,data)
		allow_deposit = not catalog[data.kind].role in ["warehouse","storage","inlet","outlet"] and data.slots.has(equipment_panel.InventorySlot.INPUT)
	player_inventory.display(player_items, not allow_deposit)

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
	for title in ["携帯品","補給","倉庫","製造","生産管理"]:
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
	feedback.text = success if error.is_empty() else error
	refresh()
	fill_terminal()

func amounts(items):
	var result = {}
	for item in items:
		result[item.kind] = item.amount
	return result

func ship(key, number, send):
	var before = amounts(Context.get_player_inventory()).get(key,0)
	var error = Context.supply(key, int(number.value) if number is SpinBox else number, send)
	var amount = abs(before - amounts(Context.get_player_inventory()).get(key,0))
	var text = ("返送 " if send else "補給 ") + names[key].title + " ×" + str(amount)
	if error.is_empty():
		field.effect("send" if send else "receive", Context.get_player_location(),text)
	done(error,text)

func quantity(parent, maximum, value):
	var input = SpinBox.new()
	input.max_value = maximum
	input.value = value
	parent.add_child(input)
	return input

func edge_text(edge):
	var state = "詰まり" if edge.blocked else ("搬送中" if edge.progress >= 0 else "待機")
	return "  配管 #%d   %s → %s   %s" % [edge.id,edge.path[0].floor(),edge.path[-1].floor(),state]

func node_text(node):
	return "  %s   %s   %s" % [catalog[node.kind].title,node.pos,node.status]

func fill_terminal():
	production_rows.clear()
	stock_labels.clear()
	for child in rows.get_children():
		rows.remove_child(child)
		child.queue_free()
	var data = Context.industry(true)
	var bag = amounts(Context.get_player_inventory())
	var stock = amounts(Context.get_base_inventory())
	match tabs.current_tab:
		0,1:
			var sending = tabs.current_tab == 0
			row("余った消耗品を拠点へ返送できます" if sending else "拠点に消耗品を発注します")
			for k in data.carry:
				var line = row("%s    携帯 %d / %d    拠点 %d" % [names[k].title,bag.get(k,0),data.carry[k],stock.get(k,0)])
				var n = quantity(line,data.carry[k],1)
				action(line,"返送" if sending else "補給",ship.bind(k,n,sending))
				action(line,"全返送" if sending else "全補充",ship.bind(k,data.carry[k],sending))
		2:
			row("品目ごとの上限  %d    /    倉庫に隣接して増築できます" % data.limit)
			for node in data.nodes:
				var info = catalog[node.kind]
				if info.role == "warehouse":
					var line = row("倉庫 %s  Lv.%d" % [node.pos,node.level+1])
					action(line,"強化  保管ユニット ×1",upgrade.bind(node.pos))
				if info.role == "outlet":
					var line = row("搬出口 %s  最低備蓄" % [node.pos])
					var n = quantity(line,data.limit,node.reserve)
					var pick = OptionButton.new()
					line.add_child(pick)
					for k in names:
						pick.add_item(names[k].title,k)
					pick.select(pick.get_item_index(node.filter))
					action(line,"設定",configure.bind(node.pos,pick,n))
			for k in names:
				stock_labels[k] = row("%s   ×%d" % [names[k].title,stock.get(k,0)]).get_child(0)
		3:
			var line = row("注文 %d    %s" % [data.orders,data.message])
			current_order = line.get_child(0)
			queue_label = label(rows,data.queue)
			queue_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
			if data.orders:
				action(line,"先頭を取消",request.bind(-1))
			for recipe in data.recipes:
				var b = action(rows,recipe.label,request.bind(recipe.id))
				production_rows[recipe.id] = b
				b.disabled = not recipe.ok
				b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		4:
			for node in data.nodes:
				production_rows[node.pos] = row(node_text(node)).get_child(0)
			for edge in data.edges:
				var line = row(edge_text(edge))
				production_rows[edge.id] = line.get_child(0)
				action(line,"撤去",disconnect_line.bind(edge.id))

func disconnect_line(id):
	done(Context.remove_line(id),"配管を回収しました")

func request(id):
	done(Context.manufacture(id),"注文を取り消しました" if id < 0 else "製造を発注しました")

func upgrade(pos):
	done(Context.setup(pos,0,0),"倉庫を強化しました")

func configure(pos,pick,n):
	if pick.selected >= 0:
		done(Context.setup(pos,pick.get_selected_id(),int(n.value)),"搬出口を設定しました")
