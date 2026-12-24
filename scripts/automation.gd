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
var selected_cell: Variant = null

func _ready():
	catalog = Context.get_automation_catalog()
	equipment_ids = catalog.keys()
	var icons = {}
	var items = Context.get_item_catalog()
	for id in items:
		var entry = items[id]
		var icon = load(entry.image)
		if icon is Image:
			icon = ImageTexture.create_from_image(icon)
		icons[id] = [icon, entry.title + "\n" + entry.description]
	for window in [player_inventory, equipment_panel]:
		window.set_icons(icons)
	for i in equipment_ids.size():
		var id = equipment_ids[i]
		var info = catalog[id]
		var button := Button.new()
		button.focus_mode = Control.FOCUS_NONE
		var shortcut := "%d   " % (i + 1) if i < 4 else ""
		equipment_labels[id] = "%s%s%s%s" % [shortcut, "→ " if info.input else "", info.title, " →" if info.output else ""]
		button.pressed.connect(select_mode.bind(field.Mode.NONE, id))
		hotbar.add_child(button)
		hotbar.move_child(button, i)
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
	field.select_mode(mode, kind, catalog[kind].size if catalog.has(kind) else Vector2i.ONE)
	selected_cell = null
	for window in [player_inventory, equipment_panel]:
		window.hide()
	for i in field.Mode.size():
		$Modes.get_child(i).modulate = Color.AQUAMARINE if mode == i and kind < 0 else Color.WHITE
	for id in equipment_buttons:
		equipment_buttons[id].modulate = Color.AQUAMARINE if kind == id else Color.WHITE
	show_message("左クリックで配置   /   右クリックで解除" if kind >= 0 else "")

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
		select_mode(field.Mode.NONE)

func toggle_inventory():
	var closing = player_inventory.visible and not equipment_panel.visible
	select_mode(field.Mode.NONE)
	if not closing:
		player_inventory.show()
		refresh()

func open_equipment(cell):
	select_mode(field.Mode.NONE)
	selected_cell = cell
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
		select_mode(field.Mode.NONE)
	show_message(error)
	refresh()

func _on_field_notice(text: String):
	show_message(text)
	refresh()

func refresh():
	var version := Context.get_player_inventory_version()
	if version != inventory_version:
		inventory_version = version
		player_items = Context.get_player_inventory()
		var amounts := {}
		for item in player_items:
			amounts[item.kind] = item.amount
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
		allow_deposit = data.slots.has(equipment_panel.InventorySlot.INPUT)
	player_inventory.display(player_items, not allow_deposit)
