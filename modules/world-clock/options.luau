local function city(key: string, label: string, name: string, latitude: number, longitude: number)
    section(key, label, function()
        option("name", "Name", text(name))
        option("latitude", "Latitude", number(latitude))
        option("longitude", "Longitude", number(longitude))
    end)
end

city("home", "Home", "Lagos", 6.455, 3.384)
city("second", "Second city", "London", 51.507, -0.128)
city("third", "Third city", "Tokyo", 35.676, 139.65)
