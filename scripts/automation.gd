extends Control

@onready var field = $Field
@onready var panel = $Equipment
@onready var bag = $Player
var catalog: Dictionary
var kinds: Array
var selected: Variant = null

func _ready():
	catalog = Context.get_automation_catalog()
	kinds = catalog.keys()
	var icons = {}
	var items = Context.get_item_catalog()
	for id in items:
		var entry = items[id]
		icons[id] = [load(entry.image), entry.title + "\n" + entry.description]
	for window in [bag, panel]:
		window.set_icons(icons)
	for i in kinds.size():
		var id = kinds[i]
		var info = catalog[id]
		var button = $Hotbar.get_child(i)
		button.text = " %d   %s%s%s " % [i+1,"→ " if info.input else "",info.title," →" if info.output else ""]
		button.pressed.connect(choose.bind(0,id))
	for i in 4:
		$Modes.get_child(i).pressed.connect(choose.bind(i))
	$Hotbar/Button4.pressed.connect(inventory)
	for window in [bag, panel]:
		window.closed.connect(choose.bind(0))
		window.transfer.connect(move_stack.bind(window == bag))
	panel.enabled_changed.connect(toggle)
	panel.dismantle.connect(dismantle)
	field.notice.connect(message)
	field.equipment.connect(open_equipment)
	$Refresh.timeout.connect(refresh)
	choose(0)

func message(text):
	$Message.text = text

func choose(mode, kind = -1):
	$Refresh.stop()
	field.choose(mode, kind)
	selected = null
	for window in [bag, panel]:
		window.hide()
	for i in 4:
		$Modes.get_child(i).modulate = Color.AQUAMARINE if mode == i and kind < 0 else Color.WHITE
		$Hotbar.get_child(i).modulate = Color.AQUAMARINE if kind == kinds[i] else Color.WHITE
	message("左クリックで配置   /   右クリックで解除" if kind >= 0 else "")

func _unhandled_input(event):
	if event is InputEventKey and event.pressed and not event.echo:
		match event.keycode:
			KEY_1, KEY_2, KEY_3, KEY_4: choose(0,kinds[event.keycode-KEY_1])
			KEY_E, KEY_I: inventory()
			KEY_ESCAPE: choose(0)
	if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_RIGHT:
		choose(0)

func inventory():
	var closing = bag.visible and not panel.visible
	choose(0)
	if not closing:
		bag.show()
		$Refresh.start()
		refresh()

func open_equipment(cell):
	choose(0)
	selected = cell
	bag.show()
	panel.show()
	$Refresh.start()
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

func refresh():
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
	bag.display(Context.get_player_inventory(), not allow_deposit)
