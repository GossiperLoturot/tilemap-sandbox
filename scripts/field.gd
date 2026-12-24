extends Control

signal equipment(cell: Vector2i)
signal notice(text: String)
@onready var camera := get_viewport().get_camera_3d()
var kind := -1
enum Mode { NONE, TILE, BLOCK, ENTITY }
var mode: int = Mode.NONE
var footprint := Vector2i.ONE

func select_mode(new_mode: int, new_kind: int, new_footprint: Vector2i):
	mode = new_mode
	kind = new_kind
	footprint = new_footprint
	set_process(mode != Mode.NONE or kind >= 0)
	queue_redraw()

func get_mouse_world_position() -> Vector2:
	var p = camera.project_ray_origin(get_viewport().get_mouse_position())
	return Vector2(p.x,p.y)

func _process(_delta):
	queue_redraw()

func _unhandled_input(event):
	if not event is InputEventMouseButton or not event.pressed or event.button_index != MOUSE_BUTTON_LEFT:
		return
	var pos = get_mouse_world_position()
	var cell = Vector2i(pos.floor())
	if kind >= 0:
		notice.emit(Context.place_block(kind,cell))
	elif mode in [Mode.NONE, Mode.BLOCK] and Context.has_equipment(cell):
		equipment.emit(cell)
	elif mode != Mode.NONE:
		var target = Context.inspect_target(mode,pos)
		if target.get("harvest",false):
			notice.emit(Context.break_target(mode,pos))
		else:
			notice.emit(target.get("title",""))

func world_to_screen(p: Vector2) -> Vector2:
	return camera.unproject_position(Vector3(p.x,p.y,0))

func _draw():
	$Selection.hide()
	if not is_processing() or get_viewport().gui_get_hovered_control():
		return
	var pos = get_mouse_world_position()
	var start = pos.floor()
	var end = start + Vector2.ONE
	var tint = Color.AQUAMARINE
	if kind >= 0:
		end = start + Vector2(footprint)
		if not Context.can_place_block(kind,Vector2i(start)):
			tint = Color.TOMATO
	elif mode != Mode.NONE:
		var data = Context.inspect_target(mode,pos)
		if data.is_empty():
			return
		start = data.min
		end = data.max
		$Selection.text = data.title
		$Selection.position = get_local_mouse_position() + Vector2(16,12)
		$Selection.show()
	else:
		return
	var rect = Rect2(world_to_screen(start),world_to_screen(end)-world_to_screen(start)).abs()
	draw_rect(rect,Color(tint,0.22))
	draw_rect(rect,tint,false,2)
