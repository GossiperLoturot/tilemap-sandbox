extends Node

@onready var ui = get_parent()
@onready var field = ui.field
var api = Context.interaction
var handles = {}
var tool
var focus
var pinned
var locked := false
var status := Label.new()
var driver
var riding := false
var suspended := false
var actions := HBoxContainer.new()
var buttons := {}
var tools := {}
var bindings = {&"mount": KEY_F, &"dismount": KEY_F, &"harvest": KEY_F, &"cargo": KEY_C, &"light": KEY_L, &"brake": KEY_SPACE, &"fire": -1, &"machine_gun": -2, &"use": -1, &"break": -1}
var labels = {&"break":"破壊", &"cargo":"収納", &"activate":"起動", &"deactivate":"停止", &"remove":"撤去"}
var pointer := Vector2.ZERO

func bind_key(id, key):
	var name = "play_" + str(id)
	if InputMap.has_action(name):
		return
	InputMap.add_action(name)
	var event
	if key < 0:
		event = InputEventMouseButton.new()
		event.button_index = -key
	else:
		event = InputEventKey.new()
		event.keycode = key
	InputMap.action_add_event(name,event)

func shortcut(id):
	var name = "play_" + str(id)
	if not InputMap.has_action(name):
		return ""
	var keys = InputMap.action_get_events(name)
	if keys.is_empty():
		return ""
	if keys[0] is InputEventMouseButton:
		return {1:"左クリック ",2:"右クリック ",3:"中クリック "}.get(keys[0].button_index,keys[0].as_text())
	return keys[0].as_text() + "  "

func _ready():
	for pair in [["inventory",KEY_E],["inventory_alt",KEY_I],["cancel",KEY_ESCAPE],["clear",-2],["pin",-3]]:
		bind_key(pair[0],pair[1])
	for i in range(4):
		bind_key(str(i+1),KEY_1+i)
	for id in bindings:
		bind_key(id,bindings[id])
	ui.add_child(actions)
	actions.add_child(status)
	actions.set_anchors_preset(Control.PRESET_BOTTOM_LEFT)
	actions.position = Vector2(16, -108)
	actions.grow_vertical = Control.GROW_DIRECTION_BEGIN
	var index = 0
	for item in Context.catalog.get_items():
		var t = api.item(item.item_id)
		for info in api.get_actions(t):
			if info.action != &"use":
				continue
			var name = str(index + 5)
			bind_key(name,KEY_5 + index)
			var b = Button.new()
			b.focus_mode = Control.FOCUS_NONE
			b.text = shortcut(name) + item.title
			b.toggle_mode = true
			b.pressed.connect(select_tool.bind(t))
			ui.hotbar.add_child(b)
			tools[name] = [b,t]
			index += 1

func select_tool(t):
	ui.select_mode(SelectionMode.NONE)
	tool = t

func reset():
	tool = null
	pinned = null
	locked = false
	focus = null
	cancel_all()

func cancel_all():
	for h in handles.values():
		api.cancel(h)
	handles.clear()

func _exit_tree():
	cancel_all()

func _notification(what):
	if what == NOTIFICATION_APPLICATION_FOCUS_OUT:
		suspended = true
		cancel_all()
	elif what == NOTIFICATION_APPLICATION_FOCUS_IN:
		suspended = false

func blocked():
	return suspended or ui.terminal.visible or ui.player_inventory.visible or ui.equipment_panel.visible

func make_input(id):
	var data = InteractionInput.new()
	data.position = pointer
	data.strength = 1.0
	if id == &"move":
		data.direction = Input.get_vector("left","right","down","up")
	return data

func finish(id):
	if handles.has(id):
		var result = api.end(handles[id])
		handles.erase(id)
		if not result.success:
			ui.show_message(result.message)

func start(id):
	if focus == null or blocked() or handles.has(id):
		return
	for info in api.get_actions(focus):
		if info.action != id:
			continue
		if not info.available:
			ui.show_message(info.message)
			return
		var data = make_input(id)
		if info.trigger == InteractionTrigger.INSTANT:
			var result = api.execute(focus,id,data)
			ui.show_message(result.message)
			if result.success and id == &"cargo":
				ui.open_cargo(focus)
			elif result.success and id in [&"mount",&"dismount"]:
				ui.select_mode(SelectionMode.NONE)
			elif result.success and id == &"remove":
				ui.refresh()
		else:
			var result = api.begin(focus,id,data)
			if result.success:
				handles[id] = result.handle
			else:
				ui.show_message(result.message)
		return

func continuous(target,id,enabled):
	if not enabled:
		finish(id)
		return
	if not handles.has(id):
		var result = api.begin(target,id,make_input(id))
		if result.success:
			handles[id] = result.handle

func pick():
	if locked:
		if not api.get_actions(pinned).is_empty():
			focus = pinned
			return
		locked = false
		pinned = null
	pointer = field.get_mouse_world_position()
	focus = driver if riding else tool
	if focus == null and field.kind < 0 and field.mode != SelectionMode.NONE:
		var selection = Context.selection.inspect(field.mode,pointer)
		if selection != null:
			focus = selection.target
			if field.mode == SelectionMode.ENTITY and Context.vehicle.get_info(focus) != null:
				pinned = focus
		elif field.mode == SelectionMode.ENTITY and pinned != null and Context.entity.exists(pinned):
			focus = pinned

func _process(_delta):
	if not Context.is_open():
		return
	var current = Context.player.get_control_target()
	if current == null:
		reset()
		actions.hide()
		return
	if driver == null or current.entity_id != driver.entity_id:
		reset()
		driver = current
		riding = Context.vehicle.get_info(driver) != null
	if locked and api.get_actions(pinned).is_empty():
		reset()
	actions.visible = not blocked()
	for entry in tools.values():
		entry[0].disabled = riding or Context.inventory.get_amount(ui.bag,entry[1].item_id) == 0
		entry[0].button_pressed = tool == entry[1]
	if blocked():
		cancel_all()
		return
	if get_viewport().gui_get_hovered_control() == null:
		pick()
	if riding:
		var data = Context.entity.get_info(driver)
		status.text = "%s  HP %d/%d" % [data.title,data.health,data.max_health]
	else:
		status.text = "対象固定中 · 中クリックで解除" if locked else ("中クリックで対象固定" if focus != null and tool == null else "")
	ui.get_node("Modes").visible = not riding
	for b in ui.equipment_buttons.values():
		b.visible = not riding
	continuous(driver,&"move",make_input(&"move").direction != Vector2.ZERO)
	continuous(driver,&"aim",riding)
	for id in handles.keys():
		if not api.update(handles[id],make_input(id)).success:
			handles.erase(id)
	refresh_actions()

func refresh_actions():
	var seen = {}
	if focus != null:
		for info in api.get_actions(focus):
			var id = info.action
			if id in [&"move",&"aim",&"place"]:
				continue
			seen[id] = true
			if not buttons.has(id):
				var b = Button.new()
				b.focus_mode = Control.FOCUS_NONE
				b.button_down.connect(start.bind(id))
				b.button_up.connect(finish.bind(id))
				actions.add_child(b)
				buttons[id] = b
			var button = buttons[id]
			button.text = shortcut(id) + str(labels.get(id,info.title))
			if id == &"light":
				button.text += " ON" if Context.vehicle.get_info(focus).light_on else " OFF"
			button.disabled = not info.available and not handles.has(id)
			button.tooltip_text = info.message
	for id in buttons:
		buttons[id].visible = seen.has(id)

func _input(event):
	if event is InputEventMouseButton or event is InputEventKey:
		for id in handles.keys():
			if bindings.has(id) and event.is_action_released("play_" + str(id)):
				finish(id)

func _unhandled_input(event):
	if not event.is_pressed() or event.is_echo() or suspended:
		return
	if event.is_action_pressed("play_inventory") or event.is_action_pressed("play_inventory_alt") or event.is_action_pressed("play_cancel"):
		ui.handle_shortcut(event)
		return
	if blocked():
		return
	if get_viewport().gui_get_hovered_control() == null:
		pick()
	if not riding and event.is_action_pressed("play_pin") and tool == null and field.kind < 0:
		locked = not locked and focus != null and not api.get_actions(focus).is_empty()
		pinned = focus if locked else null
		return
	if not riding:
		for name in tools:
			if event.is_action_pressed("play_" + name) and not tools[name][0].disabled:
				select_tool(tools[name][1])
				return
	if focus != null:
		for info in api.get_actions(focus):
			var id = info.action
			if id == &"break" and Context.equipment.exists_at(Context.world.world_to_cell(pointer)):
				continue
			if bindings.has(id) and event.is_action_pressed("play_" + str(id)):
				start(id)
				return
	if not riding:
		ui.handle_shortcut(event)
		field.click(event)
