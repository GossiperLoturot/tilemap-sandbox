extends GridContainer

signal chosen(item: int)
const SLOT = preload("res://scenes/inventory_slot.tscn")
@export var capacity := 32
var icons := {}
var previous: Array = []

func _ready():
	_add_slots(capacity)
	get_parent().custom_minimum_size.y = get_combined_minimum_size().y

func _add_slots(count: int):
	while get_child_count() < count:
		var slot = SLOT.instantiate()
		add_child(slot)
		slot.pressed.connect(func(): chosen.emit(slot.get_meta("item")))

func display(rows: Array, locked := false):
	if previous == [rows, locked]:
		return
	previous = [rows, locked]
	_add_slots(rows.size())
	for i in get_child_count():
		var slot = get_child(i)
		slot.visible = i < maxi(capacity, rows.size())
		slot.disabled = locked or i >= rows.size()
		if i >= rows.size():
			slot.icon = null
			slot.tooltip_text = ""
			slot.get_node("Count").text = ""
			continue
		var row = rows[i]
		slot.set_meta("item", row.item_id)
		slot.icon = icons[row.item_id][0]
		slot.tooltip_text = icons[row.item_id][1]
		slot.get_node("Count").text = str(row.amount)