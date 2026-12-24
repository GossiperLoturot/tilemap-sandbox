extends Control

@onready var field = $Field
@onready var panel = $Equipment
@onready var bag = $Player
@onready var hotbar := $Hotbar/Buttons
var catalog: Dictionary
var kinds: Array
var equipment_buttons: Dictionary
var equipment_labels: Dictionary
var selected: Variant = null

func _ready():
	catalog = Context.get_automation_catalog()
	kinds = catalog.keys()
	var icons = {}
	var items = Context.get_item_catalog()
	for id in items:
		var entry = items[id]
		var icon = load(entry.image)
		if icon is Image:
			icon = ImageTexture.create_from_image(icon)
		icons[id] = [icon, entry.title + "\n" + entry.description]
	for window in [bag, panel]:
		window.set_icons(icons)
	for i in kinds.size():
		var id = kinds[i]
		var info = catalog[id]
		var button := Button.new()
		button.focus_mode = Control.FOCUS_NONE
		var shortcut := "%d   " % (i + 1) if i < 4 else ""
		equipment_labels[id] = "%s%s%s%s" % [shortcut, "→ " if info.input else "", info.title, " →" if info.output else ""]
		button.pressed.connect(choose.bind(0,id))
		hotbar.add_child(button)
		hotbar.move_child(button, i)
		equipment_buttons[id] = button
	for i in 4:
		$Modes.get_child(i).pressed.connect(choose.bind(i))
	hotbar.get_node("Inventory").pressed.connect(inventory)
	for window in [bag, panel]:
		window.closed.connect(choose.bind(0))
		window.transfer.connect(move_stack.bind(window == bag))
	panel.enabled_changed.connect(toggle)
	panel.dismantle.connect(dismantle)
	field.notice.connect(_on_field_notice)
	field.equipment.connect(open_equipment)
	$Refresh.timeout.connect(refresh)
	choose(0)
	refresh()
	$Refresh.start()

func message(text):
	$Message.text = text

func choose(mode, kind = -1):
	field.choose(mode, kind, catalog[kind].size if catalog.has(kind) else Vector2i.ONE)
	selected = null
	for window in [bag, panel]:
		window.hide()
	for i in 4:
		$Modes.get_child(i).modulate = Color.AQUAMARINE if mode == i and kind < 0 else Color.WHITE
	for id in equipment_buttons:
		equipment_buttons[id].modulate = Color.AQUAMARINE if kind == id else Color.WHITE
	message("左クリックで配置   /   右クリックで解除" if kind >= 0 else "")

func _unhandled_input(event):
	if event is InputEventKey and event.pressed and not event.echo:
		match event.keycode:
			KEY_1, KEY_2, KEY_3, KEY_4:
				var index: int = event.keycode - KEY_1
				if index < kinds.size() and not equipment_buttons[kinds[index]].disabled:
					choose(0, kinds[index])
			KEY_E, KEY_I: inventory()
			KEY_ESCAPE: choose(0)
	if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_RIGHT:
		choose(0)

func inventory():
	var closing = bag.visible and not panel.visible
	choose(0)
	if not closing:
		bag.show()
		refresh()

func open_equipment(cell):
	choose(0)
	selected = cell
	bag.show()
	panel.show()
	refresh()

func move_stack(slot, key, deposit):
	var amount = 2147483647 if Input.is_key_pressed(KEY_SHIFT) else 1
	if panel.visible:
		message(Context.transfer_item(selected,slot,key,amount,deposit))
	refresh()

func toggle(enabled):
	message(Context.set_block_enabled(selected, enabled))
	refresh()

func dismantle():
	var error = Context.remove_block(selected)
	if error.is_empty():
		choose(0)
	message(error)
	refresh()

func _on_field_notice(text: String):
	message(text)
	refresh()

func refresh():
	var player_items := Context.get_player_inventory()
	var amounts := {}
	for item in player_items:
		amounts[item.kind] = item.amount
	for id in equipment_buttons:
		var amount: int = amounts.get(catalog[id].item_id, 0)
		var button: Button = equipment_buttons[id]
		button.text = " %s ×%d " % [equipment_labels[id], amount]
		button.disabled = amount == 0
	if field.kind >= 0 and equipment_buttons[field.kind].disabled:
		equipment_buttons[field.kind].modulate = Color.WHITE
		field.choose(0, -1, Vector2i.ONE)
	if not bag.visible and not panel.visible:
		return
	var allow_deposit = false
	if panel.visible:
		var data = Context.inspect_block(selected)
		if data.is_empty():
			choose(0)
			return
		panel.equipment(catalog[data.kind].title,data)
		allow_deposit = data.slots.has(0)
	bag.display(player_items, not allow_deposit)
