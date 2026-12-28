extends SceneTree

func _initialize():
	run.call_deferred()

func run():
	var p := Context.player
	assert(not Context.is_open())
	assert(p.spawn().error_code == ErrorCode.NOT_INITIALIZED)
	assert(Context.open(root).success)
	assert(not p.exists())
	Context.process(0.01)
	var initial := Context.inventory.get_global_version()
	assert(initial >= 0 and not Context.inventory.get_global_items().is_empty())
	assert(p.spawn().success)
	assert(p.exists() and not p.spawn().success)
	assert(Context.inventory.get_global_version() == initial)
	p.queue_movement(Vector2.ZERO)
	var pos := p.get_position()
	var cell := Context.world.world_to_cell(Vector2(-0.1, -1.9))
	assert(cell == Vector2i(-1, -2))
	assert(Context.world.cell_to_world(cell) == Vector2(-1,-2))
	assert(Context.world.get_cell_center(cell) == Vector2(-0.5,-1.5))
	var rect := Rect2(pos - Vector2.ONE * 4, Vector2.ONE * 8)
	Context.world.generate(rect)
	Context.process(0.1)
	Context.renderer.draw(rect)
	assert(Context.get_tick() > 0)
	var c := Context.catalog
	assert(c.get_item(-1) == null and c.get_recipe(-1) == null and c.get_block(-1) == null)
	for i in c.get_items():
		assert(c.get_item(i.item_id) == i)
	for b in c.get_blocks():
		assert(c.get_block(b.block_type_id) == b)
	var inv := Context.inventory
	for i in inv.get_global_items():
		assert(inv.get_global_amount(i.item_id) == i.amount)
	assert(not inv.deposit_to_equipment(cell,0,-1,1).success)
	assert(not inv.withdraw_from_equipment(cell,2,-1,1).success)
	var s := Context.selection
	s.inspect(SelectionMode.TILE,pos)
	assert(not s.can_harvest(SelectionMode.NONE,pos))
	assert(not s.harvest(SelectionMode.NONE,pos).success)
	var e := Context.equipment
	assert(not e.can_place(-1,cell) and not e.place(-1,cell).success)
	cell = Vector2i(10000,10000)
	assert(not e.exists_at(cell) and e.get_info(cell) == null)
	assert(e.remove(cell).error_code == ErrorCode.NOT_FOUND)
	assert(not e.set_enabled(cell,true).success)
	var l := Context.logistics
	var path: Array[Vector2i] = [cell]
	assert(not l.can_connect(path) and not l.connect_line(path).success)
	assert(not l.remove_line(-1).success and l.get_line(-1) == null)
	l.get_lines()
	assert(inv.get_global_stack_limit() == 64)
	assert(e.get_all().is_empty())
	var crafting := Context.crafting
	assert(crafting.get_preview(-1) == null and not crafting.craft(-1).success)
	var initial_version := inv.get_global_version()
	for recipe in c.get_recipes():
		assert(c.get_recipe(recipe.recipe_id) == recipe)
		var preview := crafting.get_preview(recipe.recipe_id)
		assert(preview.can_craft == crafting.can_craft(recipe.recipe_id))
		if not preview.can_craft:
			assert(crafting.craft(recipe.recipe_id).error_code == preview.error_code)
	assert(inv.get_global_version() == initial_version)
	assert(not l.has_signal("item_shipped"))
	var pickups := []
	inv.item_collected.connect(func(id, amount): pickups.append([id, amount]))
	var changes := []
	var other := []
	inv.global_changed.connect(func(version): changes.append(version))
	inv.global_changed.connect(func(version): other.append(version))
	var source := -1
	var destination := -1
	for block in c.get_blocks():
		if block.output and not block.input:
			source = block.block_type_id
		if block.input and not block.output and block.role != "inlet":
			destination = block.block_type_id
	var end := cell + Vector2i(10,0)
	assert(e.can_place(source, cell) and e.place(source, cell).success)
	assert(e.place(destination,end).success)
	var stack := inv.get_global_items()[0]
	var deposit := inv.deposit_to_equipment(end, InventorySlot.INPUT, stack.item_id, 1)
	assert(deposit.success and inv.get_global_amount(stack.item_id) == stack.amount - 1)
	assert(inv.withdraw_from_equipment(end, InventorySlot.INPUT, stack.item_id, 1).success)
	assert(inv.get_global_amount(stack.item_id) == stack.amount)
	Context.process(0.0)
	assert(pickups.is_empty())
	assert(e.get_info(cell).block_type_id == source)
	assert(e.set_enabled(cell,false).success)
	path.append(end)
	assert(l.can_connect(path) and l.can_connect(path))
	var installed := l.connect_line(path)
	assert(installed.success and not l.can_connect(path))
	assert(l.get_line(installed.line_id).path.size() == 2)
	assert(l.remove_line(installed.line_id).success)
	assert(e.remove(cell).success and e.remove(end).success)
	Context.process(0.0)
	Context.process(0.0)
	await process_frame
	assert(changes.size() == 2 and changes == other)
	assert(pickups.is_empty())
	var target := Vector2.INF
	for y in range(-2, 2):
		for x in range(-2, 2):
			var center := Context.world.get_cell_center(Vector2i(x, y))
			if center.distance_to(pos) < 2.0 and s.can_harvest(SelectionMode.TILE, center):
				target = center
	assert(target.is_finite())
	var before := {}
	for stack_before in inv.get_global_items():
		before[stack_before.item_id] = stack_before.amount
	assert(s.harvest(SelectionMode.TILE, target).success)
	for step in 5:
		Context.process(0.1)
	assert(pickups.size() == 1 and pickups[0][1] == 1)
	var collected_id: int = pickups[0][0]
	assert(inv.get_global_amount(collected_id) == before.get(collected_id, 0) + 1)
	for y in range(-2, 2):
		for x in range(-2, 2):
			var center := Context.world.get_cell_center(Vector2i(x, y))
			if center.distance_to(pos) < 2.0 and s.can_harvest(SelectionMode.TILE, center):
				assert(s.harvest(SelectionMode.TILE, center).success)
	for step in 5:
		Context.process(0.1)
	var crafted := false
	for recipe in c.get_recipes():
		if crafting.can_craft(recipe.recipe_id):
			var output := recipe.outputs[0]
			var amount := inv.get_global_amount(output.item_id)
			var version := inv.get_global_version()
			assert(crafting.craft(recipe.recipe_id).success)
			assert(inv.get_global_amount(output.item_id) == amount + output.amount)
			assert(inv.get_global_version() == version + 1)
			crafted = true
			break
	assert(crafted)
	Context.close()
	assert(not p.exists())
	assert(Context.open(root).success and p.spawn().success)
	Context.close()
	var main = load("res://scenes/main.tscn").instantiate()
	main.get_node("Audio").free() # Avoid starting music in headless tests.
	root.add_child(main)
	var ui = main.get_node("UI/Interaction")
	assert(e.place(destination,cell).success)
	ui.open_equipment(cell)
	ui.refresh()
	assert(ui.tabs.tab_count == 3)
	ui.toggle_inventory()
	for i in ui.tabs.tab_count:
		ui.tabs.current_tab = i
		ui.fill_terminal()
		ui.refresh()
	main.queue_free()
	await process_frame
	print("API PASS")
	quit()