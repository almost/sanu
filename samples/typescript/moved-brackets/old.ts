export function sail(boat: Boat, wind: Wind): Course {
  return chart<Course>(boat.position, wind.direction as Degrees, { reef: 1, jib: true });
}
