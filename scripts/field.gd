extends Control

signal equipment(cell: Vector2i)
signal notice(text: String)
@onready var camera := get_viewport().get_camera_3d()
var kind := -1

var mode: int = SelectionMode.NONE
var footprint := Vector2i.ONE

var placing_belt := false
var points: Array[Vector2i] = []
var edges: Array = []
var effects: Array = []
var laying = {}
var package = load("res://images/package.webp")
var collected := {}
var batch_time := 0.0

func _ready():
	Context.inventory.item_collected.connect(_on_item_collected)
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

func _on_item_collected(item_id: int, amount: int):
	collected[item_id] = collected.get(item_id, 0) + amount

func _process(delta):
	if not Context.is_open():
		return
	edges = Context.logistics.get_lines()
	batch_time -= delta
	if batch_time <= 0 and not collected.is_empty():
		var names = get_parent().names
		var parts = []
		for key in collected:
			parts.append(names[key].title + " ×" + str(collected[key]))
		effect("send", Context.player.get_position(), "回収 " + "  ".join(parts))
		collected.clear()
		batch_time = 0.3
	for fx in effects:
		fx.t += delta / (0.5 if fx.action == "build" else 0.6)
	effects = effects.filter(func(fx): return fx.t < 1)
	queue_redraw()

func route(end):
	var path: Array[Vector2i] = []
	for p in points + [end]:
		if not path.is_empty():
			var last = path[-1]
			if last.x != p.x and last.y != p.y:
				path.append(Vector2i(p.x,last.y))
			if last == p:
				continue
		path.append(p)
	return path

func pipe_click(cell):
	if points.is_empty():
		var data = Context.equipment.get_info(cell)
		if data == null or not get_parent().catalog[data.block_type_id].output:
			notice.emit("送り元を選択してください")
			return
	elif Context.equipment.exists_at(cell):
		var error = Context.logistics.connect_line(route(cell))
		if error.success:
			laying[error.line_id] = Time.get_ticks_msec()
			points.clear()
			effect("build",cell,"敷設完了")
		notice.emit(error.message)
		return
	points.append(cell)
	notice.emit("曲がり点または送り先を選択   /   右クリックで1点戻る")

func placement(pos: Vector2, preview: bool) -> ActionResult:
	var item = Context.interaction.item(get_parent().catalog[kind].item_id)
	var input := InteractionInput.new()
	input.position = pos
	if preview:
		return Context.interaction.preview(item, &"place", input)
	return Context.interaction.execute(item, &"place", input)

func click(event):
	if not event is InputEventMouseButton or not event.pressed or event.button_index != MOUSE_BUTTON_LEFT:
		return
	var pos = get_mouse_world_position()
	var cell = Context.world.world_to_cell(pos)
	if kind >= 0:
		if placing_belt:
			pipe_click(cell)
			return
		var error = placement(pos, false)
		if error.success:
			effect("build",cell,"建築",footprint)
		notice.emit(error.message)
	elif mode in [SelectionMode.NONE, SelectionMode.BLOCK] and Context.equipment.exists_at(cell):
		equipment.emit(cell)
	elif mode != SelectionMode.NONE:
		var target = Context.selection.inspect(mode,pos)
		notice.emit(target.title if target != null else "")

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
			pos = world_to_screen(Context.player.get_position())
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
		if laying.has(e.line_id):
			var t = (Time.get_ticks_msec()-laying[e.line_id])/500.0
			if t >= 1:
				laying.erase(e.line_id)
			else:
				var stage = t*(path.size()-1)
				var i = int(stage)
				path = path.slice(0,i+2)
				path[i+1] = path[i].lerp(path[i+1],stage-i)
		draw_route(path,Color.TOMATO if e.blocked else Color.SKY_BLUE,e.progress)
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
				var path = PackedVector2Array()
				for cell in route(Vector2i(start)):
					path.append(Context.world.get_cell_center(cell))
				if Context.equipment.exists_at(Vector2i(start)):
					var plan = Context.logistics.preview_connection(route(Vector2i(start)))
					if not plan.success:
						tint = Color.TOMATO
					$Selection.text = ("ベルト ×1  %d ticks" % plan.duration) if plan.success else plan.message
					$Selection.position = get_local_mouse_position() + Vector2(16,12)
					$Selection.show()
				draw_route(path,tint,-1)
		elif not placement(pos, true).success:
			tint = Color.TOMATO
	elif mode != SelectionMode.NONE:
		var data = Context.selection.inspect(mode,pos)
		if data == null:
			return
		start = data.rect.position
		end = data.rect.end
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
