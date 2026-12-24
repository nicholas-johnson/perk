# Working with templates

## 13 · Your first ten minutes

If you've got Rust and Cargo installed, here's how I'd spend my first ten minutes with Perk.

In the terminal, type Cargo install perk dash C L I. Once that's installed, type Perk new and give the project a name. I'll call mine workshop.

Take the app starter, keep the Rust server, leave Tailwind off for this first run. Change into the workshop directory and run Perk dev.

Now resist the temptation to delete everything. There are three little experiments sitting in this project.

Open the home page. Find the words “This page” in the index template and change them. Save. Watch the browser.

Open the counter. Keep pressing plus until you get to five. There's a line of text that only turns up at five. Go and find the five in the template. Change it to two.

Then visit Hello. This time, if you go looking for the message in the markup, you'll find a reference to some data. Follow it back to the Rust file called sources.

That's your first tour. Some words we could settle when we built the site. Some words that depend on what you've been clicking. Some words that come from a Rust function when you ask for the page.

Now you can delete the bits you don't need. You've seen where they live.

## 14 · Which template do I pick?

There are two things people mean when they talk about templates in Perk. One is the project you get when you start. The other is the markup you work on every day.

Let's do the project first.

Say I've got a folder full of essays and I want to publish one every Friday. I'd start with the blog. There's a sample post called First Light. I can copy that file, write the next piece, link it from the index and build the site. The output is a directory I can publish on a static host.

Say I've got a little internal tool. People come in, see their projects, tick a box to narrow down the list. The dashboard starter shows that split beautifully. Rust checks the session and supplies the sample projects. The checkbox works locally.

Please do look at the sign-in before you put anything private behind it. Anyone can enter that demo account. You supply the real identity check and the rules for which records each person can see.

If I'm still working out what the product is, I'll start with the app. It gives me a few different kinds of pages to pull apart. There's a static option there too.

Pick the starter whose assumptions you're happiest to inherit. Changing the colour of the navigation is easy. Discovering your host can't run your application is a fairly substantial Friday afternoon.

## 15 · Read the template out loud

Here's how to read a Perk template, even if you've never seen one.

I'm looking at the recent activity section of an account page. The first line I care about says, in effect, “If show activity is true.”

So there's a decision about whether this section exists.

Inside that, there's a heading and a Refresh button. Then there's a tag called DataSource. It names activity, says to load it on the client and gives the result a local name, data.

Inside that, there's an each block. For each item in the list, give me a paragraph containing its description. And there's an else tucked into that loop. If there aren't any items, print “No recent activity.”

Now back out to the original if. What's the alternative to showing this whole thing?

A button that says, “Show recent activity.”

You can hear the user experience in the nesting. There's a difference between never having asked for activity and having asked and discovered there's none.

And there's a third possibility. We asked, and the service fell over. Perk's client loader has an error and retry path for that.

Three situations that could all look like a blank rectangle. Reading the template out loud is a surprisingly good way of spotting whether you've given each one its own answer.

## 16 · Give the total one job

Imagine a little order form. A widget costs twelve pounds. Tick the discount box and it's ten. I want three.

There's a tempting way to build this where you keep a variable for the total and diligently update it whenever you think something important has happened.

Then somebody puts a Reset button on the form. You click it and get one full-price widget for thirty pounds.

In the Perk quantity example, the things I can change get declared as state. Quantity is state. Whether the box is ticked is state.

The unit price is derived. It follows from the checkbox. The total is derived as well. It follows from the quantity and the unit price.

Bind the number field to the quantity. Bind the checkbox to that yes or no value. Now Reset can deal with the inputs and the arithmetic still holds.

There's even a little decision hiding in the moment when I delete the three to type a four. For a moment there's no number in that box. This example treats that as zero for the calculation.

That's the sort of thing I want to see in a template review. Somebody actually thought about the half second between two perfectly valid numbers.

## 17 · A component is a promise to the next page

Open the Card component in a new Perk app. It's almost comically small.

There's a section, a heading that takes a title, and a slot. The slot is a gap where the person using the card can put whatever belongs inside it.

Now look at the home page. One card explains the page. Another has a link to a counter. The card knows how to draw the box. It's completely ignorant of the fact that there's a counter anywhere on the website.

That's a good little component.

Perk can bring that component into the page while it's compiling. The styles can be scoped to the component, so the rules for that box don't have to become rules for every section somebody adds later.

And the same idea works one level up. Put a layout in a routes folder. Give it your navigation and a slot for the page. The pages underneath can share the arrangement.

My rule of thumb is to finish the sentence, “If I change this, I expect all of these places to change together.”

If I can finish that sentence confidently, I've probably found a component. If all I've noticed is that two things happen to be blue today, I might leave them alone.

## 18 · The cursor knows which row it belongs to

You're halfway through editing the title of a record. Somebody inserts a new record at the top of the list.

Which row are you editing now?

You might say, “Well, obviously, the same one.” But if the only thing the program knows about your input is that it was the third box down, we've got a problem. Your record's now fourth.

In Perk's editable records example, the loop has a key. Each row has an ID. When the order changes, Perk can match the row by that identity and keep the existing input attached to the record.

Try the opposite idea as well. There's a note field in that example inside a key block. Hit Reset note and the code changes the key on purpose. That tells Perk to give you a fresh piece of the page.

Both of those are decisions about memory. Hold on to this thing even when it moves. Throw this other thing away even though it's in exactly the same place.

When you get that right, nobody in the world is going to write in and thank you for the magnificent behaviour of their cursor.

When you get it wrong, they might save a change against the wrong customer.
