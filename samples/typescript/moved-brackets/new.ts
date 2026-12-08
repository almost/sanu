export function sail(
  boat: Boat,
  wind: Wind,
): Course {
  return chart<Course>(
    boat.position,
    wind.direction as Degrees,
    { reef: 2, jib: true },
  );
}
