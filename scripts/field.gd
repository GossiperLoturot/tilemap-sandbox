extends Control

signal equipment(cell: Vector2i)
signal notice(text: String)
@onready var camera := get_viewport().get_camera_3d()
var kind := -1
enum Mode { NONE, TILE, BLOCK, ENTITY }
var mode: int = Mode.NONE
var footprint := Vector2i.ONE

var placing_belt := false
var points: Array[Vector2i] = []
var edges: Array = []
var markers := {}
var effects: Array = []
var laying = {}
var package = load("res://images/package.webp")
var shipped := {}
var batch_time := 0.0

func _ready():
	if package is Image:
		package = ImageTexture.create_from_image(package)

func select_mode(new_mode: int, new_kind: int, new_footprint: Vector2i, belt: bool):
	placing_belt = belt
	mode = new_mode
	kind = new_kind
	footprint = new_footprint
	points.clear()

func get_mouse_world_position() -> Vector2:
	var p = camera.project_ray_origin(get_viewport().get_mouse_position())
	return Vector2(p.x,p.y)

func effect(action, pos, text = "", size = Vector2.ONE):
	effects.append({"action":action, "pos":Vector2(pos), "size":Vector2(size), "text":text, "t":0.0})

func _process(delta):
	var data = Context.industry(false)
	if data.is_empty():
		return
	edges = data.edges
	markers = data.markers
	for row in data.events:
		if row.get("craft",false):
			effect("notify",Context.get_player_location(),"納入完了 " + get_parent().names[row.kind].title + " ×" + str(row.amount))
			continue
		shipped[row.kind] = shipped.get(row.kind,0) + row.amount
	batch_time -= delta
	if batch_time <= 0 and not shipped.is_empty():
		var names = Context.get_item_catalog()
		var parts = []
		for key in shipped:
			parts.append(names[key].title + " ×" + str(shipped[key]))
		effect("send", Context.get_player_location(), "発送 " + "  ".join(parts))
		shipped.clear()
		batch_time = 0.3
	for fx in effects:
		fx.t += delta / (0.5 if fx.action == "build" else 0.6)
	effects = effects.filter(func(fx): return fx.t < 1)
	queue_redraw()

func route(end):
	var path = PackedVector2Array()
	for p in points + [end]:
		if not path.is_empty():
			var last = path[-1]
			if last.x != p.x and last.y != p.y:
				path.append(Vector2(p.x,last.y))
			if last == Vector2(p):
				continue
		path.append(Vector2(p))
	return path

func pipe_click(cell):
	if points.is_empty():
		var data = Context.inspect_block(cell)
		if data.is_empty() or not get_parent().catalog[data.kind].output:
			notice.emit("送り元を選択してください")
			return
	elif Context.has_equipment(cell):
		var error = Context.connect_line(route(cell))
		if error.is_empty():
			var installed = Context.industry(true).edges.back()
			laying[installed.id] = Time.get_ticks_msec()
			points.clear()
			effect("build",cell,"敷設完了")
		notice.emit(error)
		return
	points.append(cell)
	notice.emit("曲がり点または送り先を選択   /   右クリックで1点戻る")

func _unhandled_input(event):
	if not event is InputEventMouseButton or not event.pressed or event.button_index != MOUSE_BUTTON_LEFT:
		return
	var pos = get_mouse_world_position()
	var cell = Vector2i(pos.floor())
	if kind >= 0:
		if placing_belt:
			pipe_click(cell)
			return
		var error = Context.place_block(kind,cell)
		if error.is_empty():
			effect("build",cell,"建築",footprint)
		notice.emit(error)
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

func draw_route(path, tint, progress):
	var line = PackedVector2Array()
	var length = 0.0
	for p in path:
		var q = world_to_screen(p)
		if not line.is_empty():
			length += line[-1].distance_to(q)
		line.append(q)
	if length <= 0:
		return
	draw_polyline(line, Color("152533"), 7, true)
	draw_polyline(line, tint, 3, true)
	var distance = progress * length
	for i in range(1,line.size()):
		var a = line[i-1]
		var b = line[i]
		var axis = a.direction_to(b)
		var mid = (a+b)*0.5
		var side = axis.orthogonal()*5
		draw_colored_polygon(PackedVector2Array([mid+axis*6,mid-axis*5+side,mid-axis*5-side]),tint)
		if distance >= 0 and distance <= a.distance_to(b):
			draw_circle(a+axis*distance,5,Color.GOLD)
		distance -= a.distance_to(b)

func draw_effect(fx):
	var t = fx.t
	var pos = world_to_screen(fx.pos)
	var color = Color(0.4,1,0.94,1-t*t)
	if fx.action == "build":
		var box = Rect2(pos,world_to_screen(fx.pos+fx.size)-pos).abs()
		draw_rect(box,Color(0.1,0.6,1,0.65*(1-t)))
		draw_rect(box,color,false,2)
		for i in range(1,5):
			var offset = box.size * i/5.0
			draw_line(box.position+Vector2(offset.x,0),box.position+Vector2(offset.x,box.size.y),color)
			draw_line(box.position+Vector2(0,offset.y),box.position+Vector2(box.size.x,offset.y),color)
		var y = box.end.y-box.size.y*t
		draw_line(Vector2(box.position.x,y),Vector2(box.end.x,y),color,4)
		for i in 8:
			draw_circle(box.get_center()+Vector2.RIGHT.rotated(i*PI/4)*t*48,2,color)
		pos = box.position
	elif fx.action != "notify":
		if fx.action == "receive":
			pos = world_to_screen(Context.get_player_location())
			if t > 0.7:
				for i in 8:
					draw_circle(pos+Vector2.RIGHT.rotated(i*PI/4)*(t-0.7)*120,3,color)
		var u = t if fx.action == "send" else 1-t
		var q = pos.lerp(Vector2(get_viewport_rect().size.x+40,-40),u*u) - Vector2(0,sin(u*PI)*110)
		draw_texture_rect(package,Rect2(q-Vector2.ONE*18,Vector2.ONE*36),false)
	draw_string(ThemeDB.fallback_font,pos-Vector2(0,22+26*t),fx.text,HORIZONTAL_ALIGNMENT_LEFT,-1,16,color)

func _draw():
	for e in edges:
		var path = e.path
		if laying.has(e.id):
			var t = (Time.get_ticks_msec()-laying[e.id])/500.0
			if t >= 1:
				laying.erase(e.id)
			else:
				var stage = t*(path.size()-1)
				var i = int(stage)
				path = path.slice(0,i+2)
				path[i+1] = path[i].lerp(path[i+1],stage-i)
		draw_route(path,Color.TOMATO if e.blocked else Color.SKY_BLUE,e.progress)
	for cell in markers:
		var pos = world_to_screen(Vector2(cell) + Vector2(0.5,0.9))
		if get_viewport_rect().has_point(pos):
			draw_circle(pos,11,Color("162835"))
			draw_string(ThemeDB.fallback_font,pos+Vector2(-7,5),markers[cell],HORIZONTAL_ALIGNMENT_LEFT,-1,14,Color.AQUAMARINE)
	for fx in effects:
		draw_effect(fx)
	$Selection.hide()
	if not is_processing() or get_viewport().gui_get_hovered_control():
		return
	var pos = get_mouse_world_position()
	var start = pos.floor()
	var end = start + Vector2.ONE
	var tint = Color.AQUAMARINE
	if kind >= 0:
		end = start + Vector2(footprint)
		if placing_belt:
			if not points.is_empty():
				var path = route(Vector2i(start))
				for i in path.size():
					path[i] += Vector2.ONE*0.5
				draw_route(path,tint,-1)
		elif not Context.can_place_block(kind,Vector2i(start)):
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
	if kind >= 0 and not placing_belt:
		var ui = get_parent()
		draw_texture_rect(ui.previews[ui.catalog[kind].item_id],rect,false,Color(1,1,1,0.65))
	draw_rect(rect,Color(tint,0.22))
	draw_rect(rect,tint,false,2)
